//! A level's walk grid, the ground the engine's pathfinder searches: a grid of
//! 0.5 m cells in the level's `.arl`, each a kind and a height, read by lib-agent's
//! `navigation::GridOf` (DAOLib #156; DAOLib's dev/PARAGON_GRID.md says how its meaning was read).
//!
//! There is no single "walkable": the engine asks a different question of a cell at each place
//! (lib-agent-2's reading of the GOG exe, scratch/lib-agent-2-path-ends.md and -path-spawn.md):
//!
//! - an end, `IsFree` (0x00A46FC0, [`WalkGrid::is_free`]): a cell of kind 8 and up or 7 blocks, but
//!   only within max(radius, one cell) of the point; stamps (5, 6) and the counters do not;
//! - a straight walk (0x00A4BB80, [`WalkGrid::direct`]): the 3 by 3 cells about each sample, the
//!   placeable counter (bits 4 and 5), the mover's wideness and class, a height step over 0.5 m;
//! - the fine search (0x00A455C0 and 0x00A45AA0, [`WalkGrid::search`]): a step from a cell under 9
//!   onto one under 8; kinds 5, 6 and 7 and the counters only add cost;
//! - the coarse level (0x00A4D8E0) passes kinds 0 to 8 and answers "no mesh" (8) for a start or goal
//!   of kind 9 and up; it plans the route the fine searches follow ([`WalkGrid::search_route`]).
//!
//! [`WalkGrid::find_route_on`] is RequestPath's order (0x0073EA80) over those. The search is the engine's own
//! shape (verified against the running game's walks, scratch survey in doors.rs): a coarse route over the
//! first level's block regions and a fine A* between each two of its points ([`WalkGrid::search_route`]); the
//! fine A* keeps the node nearest the goal where it fails, and two stretches in a row that fail end the search short
//! of the goal, as found; the second coarse level restricts and halves the first's search (see [`WalkGrid::coarse_route`]).
//! The committed points are smoothed as the engine does ([`crate::ai::movement::walksmooth`]). Each A* call has its stopwatch
//! (DAOLib's dev/PATHFINDING.md section 11; [`Mover::budget`]).
//! Creature stamps (`PlaceObstacle` 0x006A3BC0: kind 6, kind 5 for a ghost, and the crowding ring in bits 6 and 7;
//! DAOLib's dev/PATHFINDING.md section 12) are written by the `stamps` module alone, for the host's `creature_stamps`; the
//! readers here ([`Mover::class`], the kind 5 and 6 tests, the ring) see them. Not ported: the physics rays (stand-ins are marked).

use crate::math::angle::RADIANS_PER_DEGREE;
use crate::math::{Quat, Vec2, Vec3};
use crate::random::Randoms;
use crate::world::placement::SafeProbe;
use std::collections::HashMap;
use std::sync::Arc;

mod stamps;
use crate::ai::movement::path_search::{
    EngineHeap, HeapItem, HeapState, corner_is_obtuse, get_cell_size, pushed_g2, relaxed_g2,
};
pub use crate::ai::movement::path_search::{Mover, UseRing};
pub use stamps::CreatureStamp;

/// What NearestFree adds to the distance before it counts a row's points (the double at 0x00B1B7D8, 0x0073E90A), so a
/// distance a hair under a whole number of steps still counts it.
const DISTANCE_SLACK: f32 = 0.01;

/// The A*'s weight on the estimate, the double at 0xAFEBC0 (`AbstractSearch::PushOpenNode` 0x00A53394): 1.2000000476837158,
/// the float 1.2 widened, not the double nearest 1.2.
const ESTIMATE_WEIGHT: f64 = 1.2f32 as f64;
/// The four bits a place byte keeps of each sixteenth (`OverrideSuperEntrancePlace` 0x00A4A9D8, `AND BL, 0xf`).
const NIBBLE_MASK: i32 = 0xF;

/// A second-level route of more than this many nodes confines the first level to its corridor: `Pathfinder::Setup`
/// (0x00A4D8E0) compares the route's length with 5 (0x00A4DBBB) before it calls SetRouteMask (0x00A464D0, at 0x00A4DBC5).
const SUPER_MASK_OVER: usize = 5;

/// A second-level route of more than this many nodes is planned to its middle node only (FindChildEntrance 0x00A4A080):
/// `Pathfinder::Setup` compares the route's length with 25 (0x00A4DBD1), as `Pathfinder::Step` does (0x00A4E2BA).
const SUPER_MIDPOINT_OVER: usize = 25;
/// A second-level block is 2 by 2 first-level blocks (FindChildEntrance 0x00A4A080's base, 2 * (...)).
const CHILD_BLOCKS_PER_SIDE: i32 = 2;
/// The middle of a route is its index over 2 (the route goal-first, 0x00A4D8E0).
const ROUTE_HALVES: usize = 2;
/// The span of FanSearch's jitter in whole degrees: the 60 its draw is taken modulo (`CCArea::FanSearch` 0x0073DF70, at
/// 0x0073E0E1 to 0x0073E0EC).
const JITTER_SPAN: u32 = 60;
/// What FanSearch takes off its jitter's draw: 45 (0x0073DF70, at 0x0073E0E1 to 0x0073E0EC).
const JITTER_OFFSET: i32 = 45;
/// The full turn FanSearch multiplies its step by for the angle between candidates: the double 360 at 0x00AF2658
/// (`FMUL` at 0x0073E063).
const FAN_TURN: f64 = 360.0;
/// What FanSearch multiplies the distance by under that product: the double 8 at 0x00B1B7C8 (`FMUL` at 0x0073E074), so
/// candidates at a distance are an eighth of the step's share of the circle apart.
const FAN_DISTANCE_SCALE: f64 = 8.0;
/// The least angle between FanSearch's candidates, whole degrees (`CMP EAX, 0x5` at 0x0073E08B).
const FAN_ANGLE_MIN: i32 = 5;
/// The greatest angle between FanSearch's candidates, whole degrees (`CMP EAX, 0x78` at 0x0073E086 and 0x0073E09A).
const FAN_ANGLE_MAX: i32 = 120;
/// The angle a candidate must be over for FanSearch to try its mirror on the other side (`CMP EBX, 0x5`, `JLE` at
/// 0x0073E1E9): the candidates straight ahead and within 5 degrees of it are tried once.
const FAN_MIRROR_OVER: i32 = 5;

/// A cell with no light subset: `Pathfinding::Grid::GetLightSubset` (0x00A49010) answers -1 for an entry of 0xFF, in the
/// 16-bit list as in the 8-bit one (the word compared with 0xFF at 0x00A49056).
const NO_LIGHT_SUBSET: u16 = 0xFF;

/// The parent byte of a first-level entrance with no second-level entrance over it: DAOLib's -1 (#215) as the
/// unsigned byte `MapAbstraction::ParentEntrance` reads (MOVZX at 0x00A49F54).
const NO_PARENT_ENTRANCE: u8 = 0xFF;

/// The driver call (RequestPath's slice, 0x00A4E1B0's counter) on which a long route's second half is planned
/// (0x00A4DDA0, lib-agent-2's pf3 section 2c): the 10th, when the super route has more than `SUPER_MIDPOINT_OVER` nodes.
/// The driver adds 1 to the counter (+0x24) first thing on every call, so calls 1 and 2 are the setup's (the super A*,
/// the first level) and the test is taken on the call where it equals 10, after the setup and before any other step
/// (0x00A4E1B0, DAOLib dev/PATHFINDING.md section 10). A call after the setup is a leg only where 0x00A4C520 answers
/// false (the path has at most 1 point beyond +0x44 and is not done), else a smoothing step ([`crate::ai::movement::walksmooth`]).
const REPLAN_CALL: usize = 10;

/// A cell's kind off the grid, as the engine answers it (0x00A49070).
const OFF_GRID: u8 = 9;

/// A door's cell kind, the one the fine search bars a path on (`MapSearchEnvironment::IsDoorCell` 0x00A45570: `CMP AL, 0x7`
/// at 0x00A4558A).
const KIND_DOOR: u8 = 7;

/// The first wall kind: no step is taken onto a cell of this kind or above (`Grid::CanStep` 0x00A455C0: `CMP AL, 0x8` at
/// 0x00A455EA).
const KIND_WALL: u8 = 8;

/// The coarse levels' diagonal step, in cells: the double at 0x00B55040, the square root of two (`FMUL` at 0x00A45723 in
/// `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670, at 0x00A4588C in the first level's 0x00A457E0).
const COARSE_DIAGONAL: f64 = std::f64::consts::SQRT_2;

/// How far a goal that is not free is looked for free ground, back toward the start, in metres
/// (RequestPath 0x0073EA80, the constant at 0x00AE1998).
pub const GOAL_REACH: f32 = 2.0;

/// What `CCPlaceable::GetPatchUseSpot` (0x0074DFB0) answers its caller, `MeleeRingSpot` (0x0074F240).
#[derive(Clone, Copy, Debug, PartialEq)]
enum PatchUseSpot {
    /// 0: no spot from the patch (none for the state, or a user inside the rectangle far from its centre); the caller makes
    /// the circle about the placeable.
    Ring,
    /// -1: the user stays where it is (`out` the user).
    Stay,
    /// 1: the line spot (`out`), the near side (`d`) and the far side (`e`).
    Spots([Vec2; 3]),
}

/// How far a melee ring's spot is searched for safe ground about it (`MeleeRingSpot` 0x0074F240 pushes the radius at its
/// `GetSafeLocation` call, 0x0074F591): for a door the float at 0x00AE7538 (0x0074F54A takes it).
const DOOR_SPOT_REACH: f32 = 1.5;
/// How far any other melee ring's spot is searched (the float at 0x00AE7130, 0x0074F54C).
const SPOT_REACH: f32 = 3.0;

/// How far a start that is not free is looked for free ground, toward the goal, in metres
/// (RequestPath, the constant at 0x00AE7308).
pub const START_REACH: f32 = 5.0;

/// How far a party member's arrival is looked for a safe place (GetSafeLocation 0x0073E370 as
/// 0x006C73C0 calls it, the constant at 0x00AE72FC).
pub const ARRIVAL_REACH: f32 = 20.0;

/// The height step between cells above which no walk crosses, in metres (0x00B59324, 0x00B592B0,
/// 0x00B59314).
const STEP_HEIGHT: f32 = 0.5;

/// `Pathfinding::Grid::s_infinityCellHeight` (0x00C4C0D0, loaded at 0x00A49325): +infinity, as its sibling
/// `s_infinityClear` (0x00C4C0C0) is taken; `CellHeightDifference`'s answer for a cell off the grid or a grid with no
/// heights, which no step height is at least.
const INFINITY_CELL_HEIGHT: f32 = f32::INFINITY;

/// The time the searches' stopwatches read: seconds on a clock that only goes forward. Vanilla measures real time, so
/// the host supplies it ([`WalkGrid::with_clock`]); the rules read no clock of their own, and with none given (a grid alone,
/// as in a test) time stands still.
#[derive(Clone)]
pub struct Clock(Arc<dyn Fn() -> f64 + Send + Sync>);

impl Clock {
    pub fn new(now: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self(Arc::new(now))
    }

    fn now(&self) -> f64 {
        (self.0)()
    }
}

impl Default for Clock {
    /// A clock that stands still.
    fn default() -> Self {
        Self::new(|| 0.0)
    }
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clock")
    }
}

/// An A* call's stopwatch ([`Mover::budget`]): started with the call, out once its limit is below the time elapsed (the
/// comparison after each neighbour, `limit < elapsed`, in `AbstractSearch::Search` 0x00A53440).
struct Stopwatch {
    started: f64,
    limit: Option<f32>,
}

impl Stopwatch {
    fn start(clock: &Clock, limit: Option<f32>) -> Self {
        Self {
            started: clock.now(),
            limit,
        }
    }

    fn out(&self, clock: &Clock) -> bool {
        self.limit
            .is_some_and(|limit| f64::from(limit) < clock.now() - self.started)
    }
}

/// An entrance of a block of the pathfinder's coarse grid: its cell, and its edges to entrances of neighbouring blocks,
/// each (block, entrance).
#[derive(Clone, Debug)]
pub struct Entrance {
    pub column: i32,
    pub row: i32,
    pub edges: Vec<(u32, u8)>,
    /// On the first level of a two-level grid, the index of the covering second-level entrance within its parent block
    /// (the block `MapAbstraction::ParentBlock` 0x00A49D10 gives); -1 otherwise (DAOLib #215).
    pub parent: i32,
}

/// A coarse level of the pathfinder's: blocks of `block_cells` cells a side, `columns` by `rows` of them, each with its
/// entrances (blocks row by row).
#[derive(Clone, Debug)]
pub struct GridLevel {
    pub block_cells: i32,
    pub columns: i32,
    pub rows: i32,
    pub blocks: Vec<Vec<Entrance>>,
}

/// A level's walk grid as its `.arl` holds it (DAOLib's `navigation::GridOf`; the host reads the file and hands this
/// over once, [`WalkGrid::new`]): cells row by row.
#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
    pub cell_size: f32,
    /// Cell (0, 0)'s corner in the level's space.
    pub base: Vec2,
    /// The z of the grid's base point (field 0xC12's third float, the engine's grid +0x8, the load 0x00A48900 at
    /// 0x00A48B22): not the floor's, but what `CellPosition` (0x00A49B70) answers off the grid.
    pub base_z: f32,
    /// A byte a cell: its kind the low four bits.
    pub cells: Vec<u8>,
    /// A height a cell, in `height_unit` metres above z = 0.
    pub heights: Vec<i16>,
    pub height_unit: f32,
    /// AreaGridClearance as written, 0 where the file has none: the engine's grid +0x34 (the load 0x00A48900 at
    /// 0x00A48AC9), the climb WalkLine (0x00685920) allows a segment.
    pub clearance: f32,
    /// AreaGridCellPadding: a cell's point from its corner, across and up; half a cell where the file has none.
    pub padding: f32,
    /// AreaGridSoundData, a byte a cell (-1 at the edges): the low nibble the footstep surface's row, the high the
    /// vegetation's.
    pub sounds: Vec<i8>,
    /// A cell's light subset, one a cell (`Pathfinding::Grid::GetLightSubset` 0x00A49010); empty where the file has none.
    pub light_subsets: Vec<u16>,
    /// The pathfinder's coarse levels: the first, and the second where the file has one.
    pub levels: Vec<GridLevel>,
}

/// One state's walk-grid patch of a placeable (DAOLib's `navigation::PatchesOf`, a `.pwk`; the host reads the file): its
/// cells (row by row, a byte each, the kind the low four bits) in the placeable's own space, a cell's point base + index *
/// cell + padding.
#[derive(Clone, Debug, Default)]
pub struct WalkPatch {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    pub base: Vec2,
    pub padding: f32,
    pub cells: Vec<u8>,
}

/// The physics scene's answers the walk grid's searches ask of the host: the level's shapes and the placeables', and the
/// creatures' controllers for the one ray that sees them. With no scene (a grid alone), nothing is cast: every line is
/// clear and a point's height is the grid's.
pub trait Scene {
    /// `GroundHeight` (0x00685430): the ground's height under a point, asked at the point's z; that z where nothing is met.
    fn ground_height(&self, at: Vec3) -> f32;

    /// `CCArea::IsSegmentClearExceptMover` (0x0067CFA0) with its creatures-excluded flag: whether the segment between two
    /// points meets none of the level's or the placeables' shapes (GetSafeLocation's reachable ray at 0x0073E575, the
    /// fan search's at 0x0073E1DC and 0x0073E2C9).
    fn segment_clear_except_creatures(&self, from: Vec3, to: Vec3) -> bool;

    /// `WalkLine` (0x00685920): whether a mover of stamp radius `radius` walks the straight line between two points
    /// through the level's shapes, climbing `clearance` at most (RequestPath's last fallback, 0x0073EE88).
    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, clearance: f32) -> bool;

    /// `CCArea::IsLocationSafe`'s ray at a candidate (0x0073DEA1 to 0x0073DF06 over 0x0067CFA0): across the probe's
    /// footprint at `at`, clear where its closest hit is nothing or the mover's own controller, and no creature of the
    /// probe's stands there.
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool;
}

/// The lift RequestPath passes WalkLine (0x00685920) for its segments: the float at 0x00B1B7B4, pushed at 0x0073EED4 and
/// handed on to each `CCArea::WalkSegment` (0x00685790).
pub const WALK_SEGMENT_LIFT: f32 = 0.5;

/// `CCArea::WalkSegment` (0x00685790): whether the segment from `from` to `to`, raised by `lift`, meets none of the
/// level's shapes. The host owns the physics scene and gives its two answers: `ground_height`, GroundHeight's
/// (0x00685430) height under a point, none where its found flag stays clear, and `clear`, whether
/// `CCArea::RaycastAllSegmentWalk` (0x006851D0) meets nothing between two points.
///
/// The segment starts at `from` with its z raised by `lift` (0x006857F4..0x0068580E). Its end is `to` with its z the
/// ground's height under `to`, asked from `to`'s z raised by twice the lift (0x00685812..0x0068581C), or `to`'s own z
/// where no ground is met (0x00685821..0x0068582E), plus the lift (0x0068583A). An end above the start by more than
/// `clearance` (`CCArea::GetGridClearance` 0x0067C950, which reads the area's grid and not the point it is passed:
/// the grid's +0x34 through `Pathfinding::Grid::GetClearance` 0x00A46830, 1.0 with no grid) is brought down to the
/// start's z plus `clearance` (0x0068584D..0x00685871: both compares strict, an end level with or below the start
/// kept). A hit answers the exe's -1 (0x00685902), no hit its 1: false and true here, as WalkLine, the one caller,
/// tests the answer against 1 alone.
///
/// Left: the loop back to 0x006857EC where the done test fails (0x0068589E..0x006858F2). 0x006851D0 copies the
/// segment's end into the output the test reads (0x0068520E..0x00685211) and rewrites it only on a hit, which leaves
/// at 0x00685902 before the test: with no hit the output's x and y are the end's own and the test holds on the first
/// pass, unless an end's x or y is a NaN, which WalkLine's caller (RequestPath 0x0073EEFF: a creature's position and
/// its command's) never passes. The fifth argument (0x0068587B) is handed on as 0x006851D0's hit detail, which that
/// function fills only on a hit (0x00685309..0x006853CE); 0x00685790 loads it at 0x0068587B to push it and touches it
/// nowhere else, and a hit answers -1.
pub fn walk_segment(
    from: [f32; 3],
    to: [f32; 3],
    lift: f32,
    clearance: f32,
    ground_height: impl FnOnce([f32; 3]) -> Option<f32>,
    clear: impl FnOnce([f32; 3], [f32; 3]) -> bool,
) -> bool {
    let [fx, fy, fz] = from;
    let [tx, ty, tz] = to;
    let start = fz + lift;
    let mut end = ground_height([tx, ty, lift + lift + tz]).unwrap_or(tz) + lift;
    if start < end && clearance < end - start {
        end = clearance + start;
    }
    clear([fx, fy, start], [tx, ty, end])
}

/// A path as RequestPath's calls end with it, for a walk no creature makes ([`WalkGrid::find_route_on`]).
#[derive(Clone, Debug)]
pub struct Route {
    /// The points, the first the start the search used, the last the goal it used.
    pub points: Vec<Vec3>,
    /// The engine's answer 6 (`PATH_ACTION_REQUIRED`): a stretch of the search has a cell of kind 7, a shut
    /// door's, on its path, which RequestPath refuses: the fine search's path builder (0x00A54EF0) looks along
    /// the path from its end for such a cell and keeps only it, and 0x00A4D1F0 answers 6 and notes the cell for it
    /// (a cell of kind 7 first on the path). The cell's middle, the one nearest the stretch's end; `points` is then
    /// empty, as the engine's path is cleared. The creature's PathBlocker (0x006A7E10) names the placeable over it
    /// ([`crate::ai::move_update::path_blocker`]), the object the scripts are then told to use.
    pub barred: Option<Vec2>,
}

/// RequestPath's calls for the tests, the grid's own and the host's ([`WalkGrid::find_route`]): the [`Route`], the call
/// each answer came on and where the creature was moved.
#[derive(Clone, Debug)]
pub struct Traced {
    pub points: Vec<Vec3>,
    /// Where the creature is to be put (SetPosition 0x00695540) before it walks: only a NearestFree
    /// hit for a start that was not free moves it; a fan search's hit changes the path's start alone.
    pub moved_start: Option<Vec2>,
    pub barred: Option<Vec2>,
    /// The RequestPath call on which the path was first walked (the first answer neither 4 nor 5: the straight walk's or
    /// the setup's 7 on call 1, else the first leg's 3 after the setup's 4s, 0x00A4D8E0), or the 6's.
    pub call: usize,
    /// The path as it stood after each call that changed it, the call first; the last is `points`.
    pub trace: Vec<(usize, Vec<Vec3>)>,
}

impl Traced {
    /// The path the engine's path object holds after `calls` driver calls: the latest [`Traced::trace`] entry made by then,
    /// else `points` (a path that came whole, or a search asked past its end).
    pub fn points_at(&self, calls: usize) -> &[Vec3] {
        self.trace
            .iter()
            .rev()
            .find(|(call, _)| *call <= calls)
            .map_or(&self.points[..], |(_, points)| &points[..])
    }
}

/// A placeable's patch as it is on a grid: the placeable's appearance (whose `.pwk` the patch is of), the state whose patch
/// it is (none stamped when the state is past the file's patches), and the place and facing it was stamped at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceableStamp {
    pub appearance: i32,
    pub state: i32,
    pub at: Vec2,
    pub facing: Vec2,
}

/// What an area of effect's radius is padded by before it is truncated to the cells it marks: the double 1.0 at 0x00ADE218
/// (`FADD` at 0x007E62F5, [`WalkGrid::mark_area_of_effect`]).
pub const AOE_MARK_PAD: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct WalkGrid {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    /// The grid's padding (Grid +0x38, subtracted by `RowOfPoint` and `ColumnOfPoint`, 0x00A49446).
    padding: f32,
    /// The corner of cell (row 0, column 0), in the level's space (x, y).
    pub base: Vec2,
    /// The base point's z (Grid +0x8, [`Grid::base_z`]).
    base_z: f32,
    bytes: Vec<u8>,
    /// AreaGridSoundData, a byte a cell: the footstep surface (low nibble) and the vegetation (high).
    sounds: Arc<Vec<i8>>,
    /// The layout's light subset of each cell ([`NO_LIGHT_SUBSET`] for none; the 8-bit list, else the 16-bit one,
    /// daolib-sys `Grid::light_subsets`), which the renderer dims a figure's sun by (figure_light.rs). Empty where
    /// the file has neither.
    light_subsets: Arc<Vec<u16>>,
    heights: Arc<Vec<i16>>,
    height_unit: f32,
    /// AreaGridClearance as written (the engine's grid +0x34): the most RequestPath's physics line climbs
    /// ([`Scene::walk_line`]).
    pub clearance: f32,
    /// The pathfinder's coarse levels, for matching the engine's searches.
    pub levels: Arc<Vec<GridLevel>>,
    /// The placeable whose patch last wrote each cell it stamped (a state's kind 7 or 8).
    stampers: HashMap<(i32, i32), u32>,
    /// Each placeable's patch on this grid, by its object: what it was stamped with. Kept with the cells it wrote, so a grid
    /// read again (an area entered or returned to, a save loaded into the area shown) starts with none, as the engine's
    /// new area does: each active placeable stamps its state's patch as it is put into the area (0x00750B10, CCPlaceable's
    /// slot 63, calls 0x0074DBA0(+0x658, 0) after SetLocation when active; DAOLib dev/PLACEABLES.md:110, :201), and a record
    /// kept beside the grid instead
    /// (issues #213, #248) took the new grid for stamped already and left the doors out of it.
    placeables: HashMap<u32, PlaceableStamp>,
    /// The traps whose detected flag this grid has applied (`CCPlaceable::ForScript_SetTrapDetected` 0x0074FBD0 acts on a
    /// change of +0x5EC alone, 0x0074FBDC): the flag's last value as the grid saw it, by its object, none for 0, so a set
    /// and a clear each count once. What was counted is not kept: the removal reads the placeable as it is then (0x0074E640).
    trap_detected: HashMap<u32, i32>,
    /// The cells each area of effect at a location counted into the placeable counter, by its object, as (row, column):
    /// the area of effect's own vector of cells (+0x4E0, pushed at 0x007E6390 as row << 16 | column), kept with the cells
    /// it counted so a grid read again starts with none ([`Self::mark_area_of_effect`]).
    areas_of_effect: HashMap<u32, Vec<(i32, i32)>>,
    /// The creatures' stamps in the bytes (kinds 5 and 6, the crowding ring) and the record each is lifted by: see
    /// the `stamps` module, the one place they are written.
    creatures: stamps::Creatures,
    /// The clock the searches' stopwatches read ([`WalkGrid::with_clock`]).
    clock: Clock,
}

impl WalkGrid {
    /// The grid of a level's layout (`<level>.arl`) as the host read it, with nothing stamped and a clock that stands still.
    pub fn new(grid: Grid) -> Self {
        Self {
            columns: grid.columns,
            rows: grid.rows,
            cell: grid.cell_size,
            padding: grid.padding,
            base: grid.base,
            base_z: grid.base_z,
            bytes: grid.cells,
            sounds: Arc::new(grid.sounds),
            light_subsets: Arc::new(grid.light_subsets),
            heights: Arc::new(grid.heights),
            height_unit: grid.height_unit,
            clearance: grid.clearance,
            levels: Arc::new(grid.levels),
            stampers: HashMap::new(),
            placeables: HashMap::new(),
            trap_detected: Default::default(),
            areas_of_effect: HashMap::new(),
            creatures: stamps::Creatures::default(),
            clock: Clock::default(),
        }
    }

    /// The grid with the host's clock for its searches' stopwatches ([`Mover::budget`]).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// The pathfinding world's timer (`Pathfinding::World` +0xE0) as `MovementPath::LookAheadApproach` (0x00A62C90) uses it:
    /// restarted at the call (its slot +4 with 0, 0x00A62CB5..0x00A62CC0), then read for the seconds since (its slot +0x10,
    /// 0x00A62D40..0x00A62D47) after each waypoint tried. The same timer interface the A* calls' limiter has
    /// (`AbstractSearch::Search` 0x00A53440), on the grid's clock ([`WalkGrid::with_clock`]).
    pub fn restarted_timer(&self) -> impl Fn() -> f32 + '_ {
        let started = self.clock.now();
        move || (self.clock.now() - started) as f32
    }

    /// `CCArea::IsLocationSafe` (0x0073DE70, creatureCheck 0) at a point, over the scene given: the grid's IsFree there
    /// with the probe's half radius halved (0x0073DE94 to 0x00A62A90; no stamps), then the one ray across the footprint
    /// (0x0073DF06 to 0x0067CFA0, [`Scene::location_ray_clear`]). With no scene nothing is cast, and only the probe's
    /// creatures can stand in the way.
    pub fn is_location_safe_in(&self, scene: Option<&dyn Scene>, at: Vec3, probe: &SafeProbe) -> bool {
        // IsFree at the half radius, then the one ray.
        let free = self.is_free_with(at.xy(), probe.half * 0.5, false, false); // 0x0073DE94 -> 0x00A62A90
        free && scene.map_or_else(|| probe.creatures_clear(at.xy()), |s| s.location_ray_clear(probe, at))
    }

    fn index(&self, row: i32, column: i32) -> Option<usize> {
        (row >= 0 && column >= 0 && row < self.rows && column < self.columns)
            .then(|| (row * self.columns + column) as usize)
    }

    /// The sound byte of the cell a point is in (`CellSoundData` 0x00A49290: the low nibble the footstep surface, the high
    /// the vegetation), as the grid holds it: a -1 cell reads 0xFF, surface 15 (carpet) and vegetation 15, not 0. 0 off the
    /// grid and where the area has none. The cell is the one `Pathfinding::World::GetCellData` (0x00A46870) reads its sound
    /// out parameter from: `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`], CALLs at 0x00A4689C and 0x00A468A6), so
    /// a point below the grid's base reads its first row or column. A grid of no columns or rows has no cell (0x00A4688B,
    /// 0x00A46891) and its out parameter is left as the caller set it, 0 (`CCCreature::UpdateSoundEmitters` 0x006AA5D9).
    pub fn sound_byte(&self, p: Vec2) -> u8 {
        let (row, column) = self.point_cell(p);
        self.index(row, column)
            .and_then(|i| self.sounds.get(i).copied())
            .map_or(0, |b| b as u8)
    }

    /// The light subset of the cell a point is in (0x00A49010, which turns 255 into -1, in the 8-bit list and the
    /// 16-bit one alike): none off the grid, for 255, or where the file has no subsets. The engine also takes a list coarser than the grid by a power of
    /// two (0x00A48FB0); every file's has one a cell, the only form read here. The cell is the one
    /// `Pathfinding::World::GetCellData` (0x00A46870) reads its light subset out parameter from: `RowOfPoint` and
    /// `ColumnOfPoint` ([`Self::point_cell`], CALLs at 0x00A4689C and 0x00A468A6), so a point below the grid's base reads
    /// its first row or column; a grid of no columns or rows has no cell (0x00A4688B, 0x00A46891), none.
    pub fn light_subset(&self, p: Vec2) -> Option<usize> {
        let (row, column) = self.point_cell(p);
        if self.light_subsets.len() != (self.rows.max(0) * self.columns.max(0)) as usize {
            return None;
        }
        self.index(row, column)
            .and_then(|i| self.light_subsets.get(i).copied())
            .filter(|s| *s != NO_LIGHT_SUBSET)
            .map(usize::from)
    }

    /// Whether two grids hold the same cells (kinds, counters, the crowding ring): for tests that a stamp lifted is back.
    pub fn same_bytes(&self, other: &WalkGrid) -> bool {
        self.bytes == other.bytes
    }

    /// `Pathfinding::Grid::CellKind` (0x00A49070): a cell's kind, its byte's low four bits (`AND AL, 0xf` at 0x00A4909F),
    /// row-major with the columns the stride (`IMUL` at 0x00A49097). [`OFF_GRID`], 9, for a cell off the grid (a row or
    /// column below 0 or at the count or past it, 0x00A4907F-0x00A49095) and on a grid that holds no cells (its array null,
    /// 0x00A49074).
    pub fn kind(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(OFF_GRID, |b| b & 0x0F)
    }

    /// `Pathfinding::MapSearchEnvironment::IsDoorCell` (0x00A45570): whether a cell's kind ([`Self::kind`], `CellKind`
    /// 0x00A49070) is a door's, [`KIND_DOOR`]. The engine's node packs the row in its low 16 bits and the column in its high
    /// 16 (0x00A4557D, 0x00A45579); a cell off the grid is kind 9, no door.
    pub fn is_door_cell(&self, row: i32, column: i32) -> bool {
        self.kind(row, column) == KIND_DOOR
    }

    /// A cell's placeable counter, bits 4 and 5 (`Pathfinding::Grid::CellCounter` 0x00A49160: `SHR EAX, 0x4; AND EAX, 0x3`
    /// at 0x00A49190): 0 off the grid (0x00A4916F-0x00A49185) and on a grid holding no cells (its array null, 0x00A49166).
    fn placeable_counter(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(0, |b| (b >> 4) & 3)
    }

    /// A cell's crowding counter, bits 6 and 7, 0 to 3, as the host's debugging shows it: 0 off the grid.
    pub fn ring_of(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(0, |b| b >> 6)
    }

    /// `Pathfinding::Grid::CellRingCounter` (0x00A49240): whether a cell's crowding counter, bits 6 and 7, is set, as 0
    /// or 1. A counter over 1 answers 1 (`AND CL, 0xc0; CMP CL, 0x40; JBE` at 0x00A49271, `MOV EAX, 0x1` at 0x00A4927A),
    /// a counter of 0 or 1 itself (`SHR EAX, 0x6` at 0x00A49286), so the costs that weigh it (`Cost` 0x00A45AA0) add one
    /// weight for any count. 0 off the grid (0x00A4924F-0x00A49265) and on a grid holding no cells (its array null,
    /// 0x00A49246).
    fn crowd_counter(&self, row: i32, column: i32) -> u8 {
        u8::from(self.ring_of(row, column) != 0)
    }

    /// Open ground in the plain sense (kind under 7: a creature's stamp, 5 and 6, is not a wall): for what is not the engine's own test, the
    /// overlay, the camera's stop and a first look for ground; a path, an end or a ring place asks
    /// [`WalkGrid::search`], [`WalkGrid::is_free`] and the rest instead.
    pub fn walkable(&self, row: i32, column: i32) -> bool {
        // A creature's stamp (5 and 6) is not ground the level lacks.
        self.kind(row, column) < 7
    }

    /// A cell's height in metres (`Grid::CellHeight` 0x00A492D0): 0 off the grid (0x00A492E6-0x00A492F9) or where the
    /// grid has no heights (0x00A492DD).
    pub fn height(&self, row: i32, column: i32) -> f32 {
        self.index(row, column)
            .and_then(|i| self.heights.get(i))
            .map_or(0.0, |&h| f32::from(h) * self.height_unit)
    }

    /// The height difference of two cells, both (row, column), in metres (`Grid::CellHeightDifference` 0x00A49320): the
    /// absolute difference of their stored heights, taken in whole units (0x00A49381-0x00A49386) and then scaled
    /// (0x00A49391). [`INFINITY_CELL_HEIGHT`] where the grid has no heights (0x00A4932E) or either cell is off the grid
    /// (0x00A4933B-0x00A49367), so that a caller's compare with 0.5 fails (`CanStep` 0x00A45608, the NaN-or-greater
    /// branch of the x87 test; `CanWalkStraight` 0x00A4BB80).
    pub fn height_difference(&self, from: (i32, i32), to: (i32, i32)) -> f32 {
        let stored = |(row, column): (i32, i32)| self.index(row, column).and_then(|i| self.heights.get(i)).copied();
        match (stored(from), stored(to)) {
            (Some(a), Some(b)) => (i32::from(a) - i32::from(b)).abs() as f32 * self.height_unit,
            _ => INFINITY_CELL_HEIGHT,
        }
    }

    /// The height of the cell a point is in (`CCArea::GetGridHeightAt` 0x0073DE20): its one tail call is
    /// `Pathfinding::World::GetCellHeight` ([`Self::cell_height`], by `RowOfPoint` and `ColumnOfPoint`), so a point below the
    /// grid's base reads its first row or column's height, not 0.
    pub fn grid_height_at(&self, p: Vec2) -> f32 {
        self.cell_height(p) // CALL 0x0073DE3C
    }

    /// The cell a point of the level (x, y) is in, as (row, column).
    pub fn cell_of(&self, p: Vec2) -> (i32, i32) {
        let local = p - self.base;
        (
            (local.y / self.cell).floor() as i32,
            (local.x / self.cell).floor() as i32,
        )
    }

    /// The cell a point is in as `Grid::RowOfPoint` (0x00A49410) and `ColumnOfPoint` (0x00A49440) give it
    /// ([`crate::ai::grid_cell::cell_index`], the grid's padding): a point below the grid's base reads its first
    /// row or column.
    pub fn point_cell(&self, p: Vec2) -> (i32, i32) {
        // The grid's own padding, subtracted at 0x00A49446 (the 0.5 the index adds is the double at 0x00AE70F8).
        let padding = self.padding;
        let to_cell = |v: f32, base: f32| crate::ai::grid_cell::cell_index(v, base, padding, self.cell);
        (to_cell(p.y, self.base.y), to_cell(p.x, self.base.x))
    }

    /// `Pathfinding::World::GetCellHeight` (0x00A473A0): the height of the cell a point is in, by `RowOfPoint` and
    /// `ColumnOfPoint` ([`Self::point_cell`]) and `CellHeight` ([`Self::height`]); 0 for a grid with no rows or columns
    /// (0x00A473BB, 0x00A473C1).
    pub fn cell_height(&self, p: Vec2) -> f32 {
        let (row, column) = self.point_cell(p);
        self.height(row, column)
    }

    /// A cell's middle on the ground, in the level's space.
    pub fn centre(&self, row: i32, column: i32) -> Vec3 {
        let p = self.base + Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * self.cell;
        p.extend(self.height(row, column))
    }

    /// A cell's middle as IsFree takes it (`Pathfinding::Grid::CellPosition` 0x00A49B70, no trace): the index times the
    /// cell (+0x30) plus the grid's padding (+0x38) plus the base (0x00A49BA9-0x00A49BC2, on the x87 stack, rounded once
    /// to a float); off the grid the base corner, the function returning early with it (0x00A49B90-0x00A49BA3).
    fn centre_of(&self, row: i32, column: i32) -> Vec2 {
        if self.index(row, column).is_none() {
            return self.base;
        }
        let at = |i: i32, base: f32| {
            (f64::from(i) * f64::from(self.cell) + f64::from(self.padding) + f64::from(base)) as f32
        };
        Vec2::new(at(column, self.base.x), at(row, self.base.y))
    }

    /// `Pathfinding::Grid::CellPosition` (0x00A49B70) with no trace (`useTrace` 0): the cell's middle as
    /// [`WalkGrid::centre_of`] takes it, at the cell's height (`CellHeight` 0x00A492D0, 0x00A49BC9). Off the grid the
    /// answer is the grid's base point as copied in first (0x00A49B76-0x00A49B8D), its z the base's own (+0x8), not a
    /// height. Every caller passes `useTrace` 0, so `TraceGround` (0x00A49890, 0x00A49BE1) is never reached.
    pub fn cell_position(&self, row: i32, column: i32) -> Vec3 {
        if self.index(row, column).is_none() {
            return self.base.extend(self.base_z);
        }
        self.centre_of(row, column).extend(self.height(row, column))
    }

    /// The ground's height at a point: its cell's.
    pub fn ground(&self, p: Vec2) -> f32 {
        let (row, column) = self.cell_of(p);
        self.height(row, column)
    }

    /// The engine's IsFree (0x00A46FC0) and the end test RequestPath and IsLocationSafe use (0x00A62A90): half the
    /// controller's +4, `Mover::stamp_radius`, no stamps, no counters.
    pub fn is_free(&self, p: Vec2, stamp_radius: f32) -> bool {
        self.is_free_with(p, stamp_radius * 0.5, false, false)
    }

    /// IsFree (`Pathfinding::Grid::CircleClear` 0x00A46FC0) with its two flags: `stamps` counts kind 6 as blocking too
    /// (flagA, 0x00A470F1), `counted` a placeable count over 0 (flagB, `CellCounter` 0x00A49160, bits 4 and 5; 0x00A47108).
    /// A grid of no columns or rows is not clear (0x00A46FF4, 0x00A46FFE), and a box whose x is unbounded or not a number
    /// is (0x00A47053, 0x00A47068: x alone is tested). The cells are those the box of the point +- `r` touches, both
    /// corners by `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`]: a negative index taken as 0, the high corner's
    /// too, so a box just below the grid's base still tests its first row or column; 0x00A470C2), cells off the grid
    /// reading 9; a blocking cell (kind 8 and up 0x00A470E3, 7 0x00A470E7) blocks only if its middle ([`Self::centre_of`])
    /// is within `r` of the point (`Geometry::PointWithinRadius2D` 0x004EB010: the squared distance rounded to a float, at
    /// most r * r; 0x00A47146) or less than one cell (+0x30) from it (the squared distance rounded to a float, its root
    /// rounded to a float; 0x00A47192). The height is not used.
    pub fn is_free_with(&self, p: Vec2, r: f32, stamps: bool, counted: bool) -> bool {
        if self.columns <= 0 || self.rows <= 0 {
            return false;
        }
        // `s_infinityClear` (0x00C4C0C0): the bound the box's x is held within.
        let bounded = p.x - r < f32::INFINITY && -f32::INFINITY < p.x + r;
        if !bounded {
            return true;
        }
        let (row_lo, column_lo) = self.point_cell(Vec2::new(p.x - r, p.y - r));
        let (row_hi, column_hi) = self.point_cell(Vec2::new(p.x + r, p.y + r));
        for row in row_lo..=row_hi {
            for column in column_lo..=column_hi {
                let kind = self.kind(row, column);
                // `CircleClear` 0x00A46FC0's walls: kind 8 and up, 7, and 6 with flagA.
                let walled = kind >= 8 || kind == 7 || (stamps && kind == 6);
                let blocked = walled || (counted && self.placeable_counter(row, column) > 0);
                if blocked {
                    let c = self.centre_of(row, column);
                    if point_within_radius_2d(c, p, r) {
                        return false; // 0x00A47146
                    }
                    // x*x + y*y + 0*0 on the x87 stack, stored as a float (0x00A47172), `_CIsqrt` stored as a float (0x00A4717F).
                    let d = c - p;
                    let squared = (f64::from(d.x) * f64::from(d.x) + f64::from(d.y) * f64::from(d.y)) as f32;
                    let distance = f64::from(squared).sqrt() as f32;
                    if distance < self.cell {
                        return false; // 0x00A47192
                    }
                }
            }
        }
        true
    }

    /// 0x00A471E0 (read 2026-10-24, for the melee ring's near-only places, `CCCreature::RefreshMeleeRing` 0x006AC510): false when
    /// a cell of kind 7 (0x00A47323) or 8 and up (0x00A4731F), among those the triangle's box touches (both corners as
    /// [`WalkGrid::is_free_with`]'s, by `RowOfPoint` and `ColumnOfPoint`, a negative index taken as 0; 0x00A47306), has its
    /// middle (0x00A49B70) in the triangle `t` by `Geometry::PointInTriangle` (0x004EB070: three cross products, each at least 0,
    /// the winding of a ring's places, centre then two vertices clockwise from +Y; 0x00A4735D). The cell's one test is
    /// `CellKind` (0x00A47318), so a creature stamp (kind 6) is open whatever the counters' bits. A grid of no columns or rows is not clear (0x00A47222, 0x00A4722C), and a box whose x is
    /// unbounded or not a number is (0x00A47297, 0x00A472AC). The box is `MINPS` and `MAXPS` of a with b, then with c
    /// (0x00A47257-0x00A47286), which answer their second operand when either is not a number: a not-a-number x in a or b
    /// drops out of the box, one in c makes it unbounded.
    pub fn triangle_clear(&self, t: [Vec2; 3]) -> bool {
        if self.columns <= 0 || self.rows <= 0 {
            return false;
        }
        let [a, b, c] = t;
        // `MINPS`/`MAXPS` per lane: the first operand where it compares less (greater), else the second.
        let minps = |u: Vec2, v: Vec2| Vec2::new(if u.x < v.x { u.x } else { v.x }, if u.y < v.y { u.y } else { v.y });
        let maxps = |u: Vec2, v: Vec2| Vec2::new(if u.x > v.x { u.x } else { v.x }, if u.y > v.y { u.y } else { v.y });
        let (min, max) = (minps(minps(a, b), c), maxps(maxps(a, b), c));
        // `s_infinityClear` (0x00C4C0C0), as in `is_free_with`.
        let bounded = min.x < f32::INFINITY && -f32::INFINITY < max.x;
        if !bounded {
            return true;
        }
        // `Geometry::PointInTriangle` (0x004EB070) of the cell's middle and a, b, c (0x00A47346-0x00A47353).
        let inside = |p: Vec2| crate::game::combat::melee_ring::point_in_triangle(p, a, b, c);
        let (row_lo, column_lo) = self.point_cell(min);
        let (row_hi, column_hi) = self.point_cell(max);
        for row in row_lo..=row_hi {
            for column in column_lo..=column_hi {
                if self.kind(row, column) >= 7 && inside(self.centre_of(row, column)) {
                    return false;
                }
            }
        }
        true
    }

    /// The straight-walk test (0x00A4BB80 through 0x00A46710/0x00A46760, flags 0 and 0; DAOLib
    /// dev/PATHFINDING.md section 3). Samples at t = 0, step, ... while t <= 1, the step half a cell of the
    /// segment's length (the end itself is a sample only if t lands on it); a sample's cell is
    /// trunc((v - padding - base) / cell + 0.5) (0x00A49410 for y, 0x00A49440 for x, the padding the grid's own AreaGridCellPadding, +0x38).
    /// At each sample: the cell's placeable counter non-zero fails; blocked are kind 8 and up, 7, kind 6 for
    /// a class 0 mover and kind 5 for any other. A wide mover (size over one cell) fails on any blocked cell
    /// of the 3 by 3; a narrow one fails if its own cell is blocked, else counts each blocked neighbour by
    /// direction in nine counters zeroed once for the whole line (0x00A4BCD8). A height step over 0.5 m
    /// between the cells of consecutive samples fails. Once, after the last sample and only if some neighbour
    /// was blocked, the ring 0, 1, 2, 5, 8, 7, 6, 3 of the 3 by 3 (row major) is walked for 12 steps, and
    /// four directions in a row with a count of 0 fail (0x00A4BE5E to 0x00A4BEF3): walls on one side refuse
    /// the line, walls on both sides let it through.
    /// The ends are on one height (z 0 both): [`WalkGrid::direct_flagged`] takes them with their heights.
    pub fn direct(&self, from: Vec2, to: Vec2, m: Mover) -> bool {
        self.direct_flagged(from.extend(0.0), to.extend(0.0), m, false, false)
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): the straight-walk test on the walk grid of the from location's
    /// area. `grid` is the one `AreaGridMap::Find` (0x00A486A0, CALL at 0x00A46721) gives for that area (`MOV EAX, [EDI + 0x20]`
    /// at 0x00A46717, EDI the first location; the goal is only passed on to the grid's test, 0x00A4673E): none
    /// answers false (0x00A46728 to 0x00A4674E); otherwise it is the grid the test runs on (stored at +0xDC, 0x00A46733)
    /// and the answer is [`WalkGrid::direct_flagged`]'s (0x00A4BB80) with the two flags as passed.
    pub fn can_walk_straight(
        grid: Option<&WalkGrid>,
        from: Vec3,
        to: Vec3,
        m: Mover,
        flag_a: bool,
        ignore_counter: bool,
    ) -> bool {
        grid.is_some_and(|g| g.direct_flagged(from, to, m, flag_a, ignore_counter))
    }

    /// [`WalkGrid::direct`] with the flags `Pathfinder::CanWalkStraight` (0x00A4BB80) takes after the points: `flag_a` lets a
    /// creature's stamp pass (kind 6 for class 0 and kind 5 for any other, 0x00A4BD78 and 0x00A4BD91) and `ignore_counter`
    /// leaves the placeable counter unasked (0x00A4BD2C). `CanWalkStraightInArea` (0x00A46760) from the look-ahead approach
    /// passes both.
    ///
    /// The step in t is half a cell over the line's length in three dimensions (`Vector3::Magnitude`'s sum of the whole
    /// difference, z too, 0x00A4BBDA-0x00A4BC08), while each sample moves half a cell along the line's unit on the ground
    /// (z cleared before `Vector3::Normalized`, 0x00A4BC76): a line that climbs takes more samples than its ground length
    /// holds, and they walk on past `to` by the difference.
    pub fn direct_flagged(&self, from: Vec3, to: Vec3, m: Mover, flag_a: bool, ignore_counter: bool) -> bool {
        const RING: [usize; 8] = [0, 1, 2, 5, 8, 7, 6, 3];
        let wide = m.size > self.cell;
        let blocked = |r: i32, c: i32| {
            let kind = self.kind(r, c);
            kind >= 8 || kind == 7 || (!flag_a && ((kind == 6 && m.class == 0) || (kind == 5 && m.class != 0)))
        };
        let length = (to - from).length();
        let step = if length > 0.0 { self.cell * 0.5 / length } else { 2.0 };
        let mut counts = [0u32; 9];
        // The cell of the sample before: the first sample's own at the start (0x00A4BCC8, 0x00A4BCD0), then the last
        // sample's (0x00A4BE1B, 0x00A4BE1F).
        let mut previous: Option<(i32, i32)> = None;
        // The samples: the start, then the point moved each pass by half a cell along the unit of the line on the ground
        // (`Vector3::Normalized` 0x00451A30 at 0x00A4BC7C, scaled at 0x00A4BC90 to 0x00A4BCA7, added at 0x00A4BE15).
        let stride = (to - from).xy().normalized() * (self.cell * 0.5);
        let mut at = from.xy();
        let mut t = 0.0f32;
        while t <= 1.0 {
            let p = at;
            at += stride;
            t += step;
            // A negative cell is taken as 0 (0x00A49410, 0x00A49440: DAOLib LY08, two readings).
            let (r, c) = self.point_cell(p);
            if !ignore_counter && self.placeable_counter(r, c) != 0 {
                return false;
            }
            // `CellHeightDifference` of the sample before's cell and this one's (0x00A4BDF1), more than 0.5 failing
            // (0x00A4BDF6-0x00A4BE01): off the grid or on a grid with no heights, every sample fails.
            if self.height_difference(previous.unwrap_or((r, c)), (r, c)) > STEP_HEIGHT {
                return false;
            }
            previous = Some((r, c));
            for dr in -1..=1 {
                for dc in -1..=1 {
                    if blocked(r + dr, c + dc) {
                        if wide || (dr == 0 && dc == 0) {
                            return false;
                        }
                        counts[((dr + 1) * 3 + dc + 1) as usize] += 1;
                    }
                }
            }
        }
        if counts.iter().any(|&n| n > 0) {
            let mut run = 0;
            for step in 0..12 {
                run = if counts[RING[step % 8]] > 0 { 0 } else { run + 1 };
                if run >= 4 {
                    return false;
                }
            }
        }
        true
    }

    /// The ray GetSafeLocation's reachable flag and the fan search cast from `from` to each candidate, as a test of the
    /// candidate alone (`CCArea::IsSegmentClearExceptMover` 0x0067CFA0 with its creatures-excluded flag, [`Scene::segment_clear_except_creatures`]): `from` and the candidate each on the ground (`GroundHeight` of the grid's
    /// height, as [`WalkGrid::walk_line`] puts its ends). With no `scene` of the host's (the grid alone, a reference), nothing
    /// is cast and every candidate is reachable.
    pub fn reach_ray<'a>(&'a self, scene: Option<&'a dyn Scene>, from: Vec2) -> impl Fn(Vec2) -> bool + 'a {
        let z = move |p: Vec2| scene.map_or(self.ground(p), |g| g.ground_height(p.extend(self.ground(p))));
        move |p| scene.is_none_or(|g| g.segment_clear_except_creatures(from.extend(z(from)), p.extend(z(p))))
    }

    /// RequestPath's last fallback (0x0073EE88 to 0x0073EF5E, DAOLib dev/PATHFINDING.md section 1), taken when the search
    /// answers none of 1, 2, 3, 4, 6 or 7: the ends' heights within 0.5 m, the test `<=` (fcomp with 0x00B1B7B4, `test
    /// ah,0x41; jp`: only a difference over 0.5, or a NaN, skips it), and WalkLine (0x00685920) clear through the level's
    /// shapes ([`Scene::walk_line`]) with the controller's +4, the stamp radius max(0.6 x PersonalSpace, 0.1)
    /// ([`Mover::stamp_radius`], 0x00A62730), and the grid's clearance (AreaGridClearance, 0 where the layout has no
    /// field 3089, as core reads it; 1.0 only with no grid, never here). With no `scene` the line is clear (0x006851D0
    /// answers 1 with no physics world). On a clear line the engine clears the path (`MovementPath::Clear` 0x00A62F30, the
    /// call at 0x0073EF10: its start, goal and found mark emptied) before SetStart and SetGoal; the caller here builds the
    /// two-point path afresh. The exe's ends carry the creature's z and the command's; this rule is given the ends on the
    /// grid (x and y), so each end's z is GroundHeight under it asked from the grid's height (the grid's height itself
    /// with no scene): a difference from the exe, listed on #169 (dev/inferences.csv).
    fn walk_line(&self, start: Vec2, goal: Vec2, m: Mover, scene: Option<&dyn Scene>) -> bool {
        const HEIGHTS: f32 = 0.5;
        let z = |p: Vec2| scene.map_or(self.ground(p), |g| g.ground_height(p.extend(self.ground(p))));
        let (a, b) = (start.extend(z(start)), goal.extend(z(goal)));
        (a.z - b.z).abs() <= HEIGHTS && scene.is_none_or(|g| g.walk_line(a, b, m.stamp_radius(), self.clearance))
    }

    /// The engine's NearestFree (0x0073E7F0, DAOLib dev/PATHFINDING.md): the first probe is one step (half a cell) along
    /// `dir` (flattened, a unit); then for d = step, 2 step, ... while d <= `reach` (d a float sum), n = trunc((d + 0.01) /
    /// step) (0xB1B7D8) and k from -n to +n the point `at + dir d + k (dir.y, -dir.x)`, k in METRES (0x0073E961 to
    /// 0x0073E988), so a row is 2n+1 points a metre apart; the first free wins. Nothing there: GetSafeLocation
    /// (0x0073E370) with the same reach (0x0073EA3E). The engine's test is IsLocationSafe (0x0073DE70): IsFree here, and one
    /// ray (0x0067CFA0) in [`WalkGrid::nearest_free_with`].
    pub fn nearest_free(&self, at: Vec2, dir: Vec2, reach: f32, m: Mover) -> Option<Vec2> {
        self.nearest_free_with(at, dir, reach, m, &|_| true)
    }

    /// [`WalkGrid::nearest_free`] with IsLocationSafe's ray: each candidate must also pass `ray` (0x0073DE70 step 2, see
    /// [`WalkGrid::get_safe_location_with`]), the first probe, the row's points and the GetSafeLocation it ends in
    /// (0x0073EA3E; all IsLocationSafe with creatureCheck 0, DAOLib dev/PATHFINDING.md :60).
    pub fn nearest_free_with(
        &self,
        at: Vec2,
        dir: Vec2,
        reach: f32,
        m: Mover,
        ray: &dyn Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        // The direction is flattened and made a unit by `Vector3::Normalized` (0x00451A30, called from 0x0073E7F0): one of
        // squared length 1e-6 or less is (1, 0, 0), so a zero direction still probes and scans along +x.
        let dir = dir.normalized();
        let step = self.cell * 0.5;
        let first = at + dir * step;
        if self.is_free(first, m.stamp_radius()) && ray(first) {
            return Some(first); // 0x0073E8B1
        }
        // A step not above 0 ends the search with nothing found (0x0073E8C6: the probe point is written out and 0
        // returned), before the rows and GetSafeLocation.
        if step <= 0.0 {
            return None;
        }
        let across = Vec2::new(dir.y, -dir.x);
        let mut d = step;
        while d <= reach {
            let n = ((d + DISTANCE_SLACK) / step) as i32;
            for k in -n..=n {
                let p = at + dir * d + across * k as f32;
                if self.is_free(p, m.stamp_radius()) && ray(p) {
                    return Some(p);
                }
            }
            d += step;
        }
        // The rows exhausted (0x0073EA10 not taken), GetSafeLocation. Its reachable flag is NearestFree's own sixth argument (pushed from [EBP + 0x18] at 0x0073EA35),
        // which every caller passes as 0 (SnapToGround at 0x006B187B, RequestPath at 0x0073EC6E and 0x0073ED0F, PartyFollow::SlotLocation at 0x007606D9,
        // PlainApproachGoal at 0x007A32E2 and 0x007A3323); the 1 pushed at 0x0073EA32 is its snap-to-ground argument, which
        // the grid's 2-D search has no use for. So no reach test here.
        self.get_safe_location_with(at, 0.0, reach, m.stamp_radius(), None, ray)
    }

    /// The engine's FanSearch (0x0073DF70, DAOLib dev/PATHFINDING.md), the start's first resort. For d from
    /// min(step, `reach`) growing by step (half a cell) while d <= `reach` (the search ends when d exceeds it): the angle
    /// increment is clamp(trunc(360 step / (8 d)), 5, 120) degrees (0x0073E05F to 0x0073E0A9); the jitter, drawn once per d,
    /// is `rand % 60 - 45`, a whole number (0x0073E0E1 to 0x0073E0EC); the candidate angles are a = 0, inc, 2 inc, ... below
    /// 180 degrees, each `at + d rotate(dir, radians(a) + jitter)`, then, for a > 5 only, the mirror
    /// `rotate(dir, jitter - radians(a))`, the jitter taken as radians though it is drawn like degrees: the +
    /// side first. A candidate wins when it is free ([`WalkGrid::is_free`]) and passes `safe`, IsLocationSafe's ray
    /// (0x0073DE70 step 2, called at 0x0073E1B4 and 0x0073E2A1, with the candidate at the start's grid height, 0x0073E022), and then `line`, the segment ray from the start to it
    /// (`IsSegmentClearExceptMover` with its flag set, called at 0x0073E1DC and 0x0073E2C9, both ends at their grid heights, 0x0073E1C4 and 0x0073E2B1: a wall or a shut door between
    /// the start and the candidate refuses it). The jitter is drawn inline from the engine's stream at 0x00C36C10 (`Randoms::symmetric_stream_below`), the one stream `RandomSymmetric` and the jump's landing angle share.
    pub fn fan_search_with(
        &self,
        start: Vec2,
        dir: Vec2,
        reach: f32,
        m: Mover,
        rng: &mut Randoms,
        safe: &dyn Fn(Vec2) -> bool,
        line: &dyn Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        // The direction's x and y made a unit by `Vector3::Normalized` (0x00451A30 at 0x0073DFF0): (1, 0) for one of squared
        // length 1e-6 or less.
        let dir = dir.normalized();
        let step = self.cell * 0.5;
        if step <= 0.0 {
            return None;
        }
        let mut d = step.min(reach);
        while d <= reach {
            // The step's share of a full turn over the scaled distance, truncated (0x0073E05F to 0x0073E081) and held
            // between the two bounds (0x0073E086 to 0x0073E0A9).
            let inc = ((f64::from(step) * FAN_TURN / (f64::from(d) * FAN_DISTANCE_SCALE)) as i32)
                .clamp(FAN_ANGLE_MIN, FAN_ANGLE_MAX);
            // The next draw of the stream at 0x00C36C10 modulo the span, less the offset (0x0073E0AD to 0x0073E0EC), made a
            // float as it is (`FILD`, `FSTP` at 0x0073E0F9).
            let jitter = (rng.symmetric_stream_below(JITTER_SPAN) as i32 - JITTER_OFFSET) as f32;
            let mut a = 0;
            while a < 180 {
                // The candidate's angle times the double at 0x00AF14C0 is radians (`FMUL` at 0x0073E13A); the jitter is
                // added to it, and on the mirror side has it taken off, as the whole number it was drawn (`FADD` at
                // 0x0073E147, `FSUB` at 0x0073E21D): the exe never makes the jitter radians, so it turns the fan by that
                // many radians (a fault of the exe's, kept as it is: #505). The direction is turned about `Vector3::UnitZ` by `Vector3::RotateAboutAxis` (the calls at
                // 0x0073E15D and past 0x0073E242).
                let radians = f64::from(a) * RADIANS_PER_DEGREE;
                for (side, angle) in [(0, radians + f64::from(jitter)), (1, f64::from(jitter) - radians)] {
                    if side == 1 && a <= FAN_MIRROR_OVER {
                        continue;
                    }
                    let p = start + dir.extend(0.0).rotate_about_axis(Vec3::Z, angle as f32).xy() * d;
                    if self.is_free(p, m.stamp_radius()) && safe(p) && line(p) {
                        return Some(p);
                    }
                }
                a += inc;
            }
            d += step;
        }
        None
    }

    /// The points GetSafeLocation (0x0073E370) tests at Chebyshev distance `r` from `at`, in its
    /// order: along the bottom (low y) and top at each x from left to right, bottom then top, then up
    /// the sides from one step above the bottom to one below the top, left then right; the sums
    /// accumulate in floats as the loops do (0x0073E512 to 0x0073E746).
    fn ring(at: Vec2, r: f32, step: f32) -> Vec<Vec2> {
        let mut out = Vec::new();
        let mut x = at.x - r;
        while x <= at.x + r {
            out.push(Vec2::new(x, at.y - r));
            out.push(Vec2::new(x, at.y + r));
            x += step;
        }
        let mut y = at.y - r + step;
        while y <= at.y + r - step {
            out.push(Vec2::new(at.x - r, y));
            out.push(Vec2::new(at.x + r, y));
            y += step;
        }
        out
    }

    /// `CCPlaceable::GetPatchUseSpot` (0x0074DFB0, DAOLib dev/PLACEABLES.md (a)): the spots of a placeable's melee ring
    /// from its patch, for [`WalkGrid::melee_ring_spot`], and the half diagonal squared it writes (`f`, (long side² +
    /// short side²) / 4, written whatever it answers once the patch is there).
    ///
    /// The rectangle (0x0074DFB0) is the state's patch turned by the facing as the stamp is: from its first cell's
    /// point less 0.5 m to its last cell's point plus 0.5 m on each axis (`columns - 1` and `rows - 1` cells on, via
    /// 0x00A49B70). The line from the user to its centre enters it at an edge (0x0074BBC0). A user it meets no edge of
    /// stays where it is when nearer the centre than the first corner is (the engine answers -1 and 0x0074F240 returns
    /// at once, no free test); that test is in space: the centre takes the user's z (0x0074E301) and the corner the
    /// placeable's, the patch's cell height 0 (`WalkPatch` has none), so `dz`, the user's z less the placeable's, adds
    /// its square to the corner's distance. Else the spot is that edge point pushed away from the centre, along the
    /// unit vector from the centre in the plane (the edge point and the centre both at the user's z, 0x0074E301 and
    /// 0x0074E308), by the user's PersonalSpace, the template's InteractRadius and the door's extra: 0.75 of the
    /// patch's long side up to 2.5 m, or 0.25 where the door's local string 12 is set and not "none" (0x0074D250, an area
    /// transition: [`UseRing::area_transition`]). A user nearer the centre than the spot would be stays at the
    /// user. The two other spots are the centre moved along the facing, turned to the line's side, by InteractRadius +
    /// PersonalSpace + 0.5 + its alignment with the line (`|facing . line|`) and back the other way, no door extra.
    fn get_patch_use_spot(
        &self,
        patch: &WalkPatch,
        at: Vec2,
        facing: Vec2,
        user: Vec2,
        dz: f32,
        ring: UseRing,
    ) -> (PatchUseSpot, f32) {
        const MARGIN: f32 = 0.5;
        // The patch's long and short sides: the larger and smaller of its columns and rows times its cell
        // (0x0074E338..0x0074E36B), and the half diagonal squared written through `f` (0x0074E36F).
        let (long, short) = {
            let (c, r) = (patch.columns as f32, patch.rows as f32);
            (c.max(r) * patch.cell, c.min(r) * patch.cell)
        };
        let half_diagonal_squared = long * long * 0.25 + short * short * 0.25;
        let length = facing.length();
        let (cos, sin) = if length > 0.0 {
            (facing.y / length, -facing.x / length)
        } else {
            (1.0, 0.0)
        };
        let to_world = |l: Vec2| Vec2::new(cos * l.x - sin * l.y + at.x, sin * l.x + cos * l.y + at.y);
        let d = user - at;
        let local_user = Vec2::new(cos * d.x + sin * d.y, -sin * d.x + cos * d.y);
        let first = Vec2::new(patch.base.x + patch.padding, patch.base.y + patch.padding);
        let lo = first - Vec2::new(MARGIN, MARGIN);
        let hi = first
            + Vec2::new(
                patch.columns.saturating_sub(1) as f32 * patch.cell,
                patch.rows.saturating_sub(1) as f32 * patch.cell,
            )
            + Vec2::new(MARGIN, MARGIN);
        let centre = (lo + hi) * 0.5;
        // The segment from the centre to the user against the rectangle's edges, from its first corner through
        // (lo.x, hi.y), the last corner and (hi.x, lo.y) back to the first (0x0074E286, 0x0074E2AA, 0x0074E2CE, 0x0074E2F2): the first edge it meets.
        let corners = [lo, Vec2::new(lo.x, hi.y), hi, Vec2::new(hi.x, lo.y)];
        let hit = corners
            .iter()
            .zip(corners.iter().cycle().skip(1))
            .find_map(|(&q0, &q1)| segment_intersection_2d(centre, local_user, q0, q1));
        let Some(edge) = hit else {
            // A user it meets no edge of is inside: it stays where it is (-1) when nearer the centre than the first
            // corner, in space (`DistanceSquared` 0x0045B080 at 0x0074E598 and 0x0074E5AB): the centre at the user's z
            // (0x0074E301), the corner at the placeable's. Else it answers 0: the circle 0x0074F240 makes about the placeable.
            let centre = centre.extend(dz);
            let inside = local_user.extend(dz).distance_squared(centre) < lo.extend(0.0).distance_squared(centre);
            let answer = if inside { PatchUseSpot::Stay } else { PatchUseSpot::Ring };
            return (answer, half_diagonal_squared);
        };
        // `Vector3::Normalized` (0x00451A30 at 0x0074E38C) of the edge point less the centre, both at the user's z
        // (0x0074E301, 0x0074E308): a way in the plane.
        let out = (edge - centre).extend(0.0).normalized();
        // `GetPatchUseSpot` 0x0074DFB0: 0x0074E39A the door, 0x0074E3AC `HasLosMask`'s answer; an area transition's the float 0.25
        // at 0x00AFF3E8 (0x0074E3DD), another door's the long side x the doubles 3.0 (0x00AF0C38) and 0.25 (0x00AE7FE8), at
        // most the float 2.5 (0x00B03B08, past the double at 0x00B1BD60).
        let extra = match (ring.door, ring.area_transition) {
            // 0x0074DFB0: the float at 0x00AFF3E8.
            (true, true) => 0.25,
            // 0x0074DFB0: the doubles at 0x00AF0C38 and 0x00AE7FE8, the float at 0x00B03B08.
            (true, false) => (long * 3.0 * 0.25).min(2.5),
            (false, _) => 0.0,
        };
        let push = extra + ring.personal_space + ring.interact;
        let line = edge + out.xy() * push;
        if line.distance_squared(centre) > local_user.distance_squared(centre) {
            return (PatchUseSpot::Stay, half_diagonal_squared);
        }
        // The facing is turned to the line's side (negated where its dot with the line is negative) before the two
        // spots are made, so the first is on the side the line comes from.
        let beyond = Vec2::new(0.0, ring.interact + ring.personal_space + out.y.abs() + MARGIN);
        let beyond = if out.y < 0.0 { -beyond } else { beyond };
        (
            PatchUseSpot::Spots([to_world(line), to_world(centre + beyond), to_world(centre - beyond)]),
            half_diagonal_squared,
        )
    }

    /// `CCPlaceable::MeleeRingSpot` (0x0074F240, slot 0x98, DAOLib dev/PLACEABLES.md (a)): where a user at `user` walks to to
    /// use a placeable at `at` (+0x120) facing `facing`, `patch` its state's walk patch.
    ///
    /// GetPatchUseSpot (0x0074DFB0, `get_patch_use_spot`) gives the spots: a user it leaves where it is (-1, a user inside
    /// the rectangle near its centre, or nearer than the line spot) is the answer at once (0x0074F62B); its three spots
    /// (1) are the line spot, the near side and the far side, the user's z theirs. Where it gives none (0, no patch or a
    /// user inside the rectangle far from its centre) the one spot is on the circle of [`UseRing::circle`] about the
    /// placeable (0x0074F2F9..0x0074F3B8): the user, at the placeable's z, within it (`DistanceSquared` 0x0045B080 against
    /// the radius squared, `<=`), else the placeable moved toward the user by the radius (`Vector3::Normalized`
    /// 0x00451A30); that circle's radius then stands for the PersonalSpace in the last reach.
    ///
    /// The first spot tried that is free (`MovementPath::IsFree` 0x00A62A90, the user's own stamp radius:
    /// [`Mover::stamp_radius`] of its PersonalSpace) and, for a door, seen (`sees`, `Combat::LineOfSight` 0x0067C750 with the
    /// spot at its grid height, 0x0074F430) is asked GetSafeLocation (0x0073E370 at 0x0074F591) within 1.5 m for a door, 3
    /// m else, snap 1, reachable 0, no creature check, minimum radius 0: the answer where it finds one. `retry` (the 5th
    /// argument) skips the line spot and the near side (0x0074F407, 0x0074F47D): only the far side is tried, and a
    /// placeable with no three spots tries none. Else GetSafeLocation about the placeable's place, its own z, within
    /// max(the half diagonal, 1) + 0.5 + that PersonalSpace (or circle) + InteractRadius (0x0074F5A3..0x0074F618), snap 0,
    /// reachable 0: its answer, none being `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`. Each GetSafeLocation's candidate is
    /// IsLocationSafe's (0x0073DE70, [`WalkGrid::is_location_safe_in`] over `scene` and the user's `probe`): the point
    /// asked at its z (put on the ground where snapped), a ring point at its grid height.
    pub fn melee_ring_spot(
        &self,
        patch: Option<&WalkPatch>,
        at: Vec3,
        facing: Vec2,
        user: Vec3,
        ring: UseRing,
        sees: &dyn Fn(Vec2) -> bool,
        scene: Option<&dyn Scene>,
        probe: &SafeProbe,
    ) -> Option<Vec2> {
        let (answer, half_diagonal_squared) = match patch {
            Some(patch) => self.get_patch_use_spot(patch, at.xy(), facing, user.xy(), user.z - at.z, ring),
            // No patch: GetPatchUseSpot answers 0 before it writes the half diagonal (0x0074DFB0), which stays 0.
            None => (PatchUseSpot::Ring, 0.0),
        };
        let (spots, z, space) = match answer {
            PatchUseSpot::Stay => return Some(user.xy()),
            PatchUseSpot::Spots(spots) => (spots.to_vec(), user.z, ring.personal_space),
            PatchUseSpot::Ring => {
                let user_on = user.xy().extend(at.z);
                let r = ring.circle;
                let spot = if f64::from(user_on.distance_squared(at)) <= f64::from(r) * f64::from(r) {
                    user.xy()
                } else {
                    (at + (user_on - at).normalized() * r).xy()
                };
                (vec![spot], at.z, r)
            }
        };
        let m = Mover {
            size: ring.personal_space,
            ..Mover::default()
        };
        // GetSafeLocation with reachable 0 about `p`, given at `z`: IsLocationSafe at the point (its z) and the rings'
        // (their grid heights).
        let safe_about = |p: Vec2, z: f32, reach: f32| {
            let ray = |q: Vec2| {
                let qz = if q == p { z } else { self.grid_height_at(q) };
                self.is_location_safe_in(scene, q.extend(qz), probe)
            };
            self.get_safe_location_with(p, 0.0, reach, m.stamp_radius(), None, &ray)
        };
        let accepted = spots
            .iter()
            .copied()
            .skip(if ring.retry { 2 } else { 0 })
            .find(|p| self.is_free(*p, m.stamp_radius()) && (!ring.door || sees(*p)));
        accepted
            .and_then(|p| {
                // A door's spot was given its grid height for the sight test (0x0074F430); snap 1 puts it on the ground
                // (`GetGroundHeight` 0x0073D520).
                let z = if ring.door { self.grid_height_at(p) } else { z };
                let z = scene.map_or(z, |s| s.ground_height(p.extend(z)));
                safe_about(p, z, if ring.door { DOOR_SPOT_REACH } else { SPOT_REACH })
            })
            .or_else(|| {
                // `_CIsqrt` of the half diagonal squared (0x0074F5A7), at least 1 (0x0074F5B4), then 0.5 (0x00AE70F8), the
                // PersonalSpace (or circle) and InteractRadius summed on the x87 stack (0x0074F5D4..0x0074F5E8).
                let half_diagonal = half_diagonal_squared.sqrt().max(1.0);
                let reach = (f64::from(half_diagonal) + 0.5 + f64::from(space) + f64::from(ring.interact)) as f32;
                safe_about(at.xy(), at.z, reach)
            })
    }

    /// The engine's GetSafeLocation (0x0073E370): `at` itself if it is safe (only with a `min_radius`
    /// of 0), then square rings about it from `min_radius` (a step, half a cell, if 0) to
    /// `max_radius`, a step more each, each point tested in [`WalkGrid::ring`]'s order; the first safe
    /// one wins. `reachable` asks a line from `at` to the candidate too (the engine's physics ray,
    /// 0x0067CFA0 with mask 0x2011124: `reach`, from [`WalkGrid::reach_ray`]). Safe is IsLocationSafe
    /// (0x0073DE70): [`WalkGrid::is_free`] here, and the ray of [`WalkGrid::get_safe_location_with`] where the caller
    /// gives one; the creature check (0x0073D780) is not run (the snap, GETSAFELOCATION and the spawn pass 0). None where
    /// nothing is found; the
    /// engine leaves the output alone and the callers keep their spot.
    pub fn get_safe_location(
        &self,
        at: Vec2,
        min_radius: f32,
        max_radius: f32,
        m: Mover,
        reach: Option<&dyn Fn(Vec2) -> bool>,
    ) -> Option<Vec2> {
        self.get_safe_location_with(at, min_radius, max_radius, m.stamp_radius(), reach, &|_| true)
    }

    /// [`WalkGrid::get_safe_location`] with IsLocationSafe's ray (0x0073DE70 step 2, DAOLib dev/PATHFINDING.md :406): a
    /// candidate is safe when `is_free` holds and `ray` does, `ray` being the one physics ray the engine casts from
    /// (x - s, y - s, z) to (x + s, y + s, z + 2 s) with s = max(0.6 PerSpace, 0.1), lifted 0.500001, mask 0x2011134
    /// (walk.rs's `safe_spot` builds it over the level's collision); the centre's z is GroundHeight, a ring point's the
    /// grid's cell height. creatureCheck's box test (0x0073D780) is off, as the snap, GETSAFELOCATION and the spawn pass 0.
    pub fn get_safe_location_with(
        &self,
        at: Vec2,
        min_radius: f32,
        max_radius: f32,
        stamp_radius: f32,
        reach: Option<&dyn Fn(Vec2) -> bool>,
        ray: &dyn Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        if min_radius == 0.0 && self.is_free(at, stamp_radius) && ray(at) {
            return Some(at);
        }
        let step = self.cell * 0.5;
        if step <= 0.0 {
            return None;
        }
        let mut r = if min_radius > 0.0 { min_radius } else { step };
        while r <= max_radius {
            for p in Self::ring(at, r, step) {
                if self.is_free(p, stamp_radius) && ray(p) && reach.is_none_or(|reach| reach(p)) {
                    return Some(p);
                }
            }
            r += step;
        }
        None
    }

    /// Sets a cell's kind, the low four bits of its byte, keeping the high four; nothing off the grid.
    pub fn set_kind(&mut self, row: i32, column: i32, kind: u8) {
        if let Some(i) = self.index(row, column) {
            self.bytes[i] = (self.bytes[i] & 0xF0) | (kind & 0x0F);
        }
    }

    /// The level's cell under each of a placeable's patch's cells, with the patch cell's kind, as
    /// `Pathfinding::World::StampPatch` (0x00A46CC0) and `StampPlaceablePatch` (0x00A46E60) visit them: column by column
    /// (+0x20, the outer loop), row by row within (+0x24), each cell's point (`Grid::CellPosition` 0x00A49B70 on the patch:
    /// the index times the cell plus the padding plus the base, rounded once to a float; its height the patch's, which
    /// `WalkPatch` has none of, so 0) turned by `Quaternion::FromTo` (0x004EDF80) from `UnitY` (0x004EDE20) to the facing
    /// (`RotateVector` 0x004CB6D0) and moved to the place (`ADDPS` at 0x00A46DB3). A facing of no length is turned as +x
    /// is (`FromTo` makes it unit by [`Vec3::normalized_or_x_axis`]), one opposite +y a half turn about +z. The patch
    /// cell's kind is its `CellKind` (0x00A49070 at 0x00A46E18): 9 where the patch holds no byte for it.
    fn footprint(&self, patch: &WalkPatch, at: Vec2, facing: Vec2) -> Vec<(i32, i32, u8)> {
        let turn = Quat::from_to(Vec3::Y, facing.extend(0.0));
        // `CellPosition` (0x00A49BA9-0x00A49BC2): on the x87 stack, one rounding to a float.
        let cell_point = |i: i32, base: f32| {
            (f64::from(i) * f64::from(patch.cell) + f64::from(patch.padding) + f64::from(base)) as f32
        };
        let mut out = Vec::new();
        for column in 0..patch.columns {
            for row in 0..patch.rows {
                let local = Vec3::new(cell_point(column, patch.base.x), cell_point(row, patch.base.y), 0.0);
                let turned = turn.rotate(local);
                let point = Vec2::new(at.x + turned.x, at.y + turned.y);
                let kind = patch
                    .cells
                    .get((row * patch.columns + column) as usize)
                    .map_or(OFF_GRID, |b| b & 0x0F);
                // The level's cell by RowOfPoint and ColumnOfPoint (0x00A49410, 0x00A49440 at 0x00A46DBD): a point below the base
                // reads row or column 0.
                let (r, c) = self.point_cell(point);
                out.push((r, c, kind));
            }
        }
        out
    }

    /// A placeable's patch stamped in as it enters a state (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 0): the
    /// patch cell's kind written (`SetCellKind` 0x00A49550, the low four bits) where the level's cell is of a kind under 8
    /// (0x00A46E08), so a cell off the level's grid (9) or a wall is left. The cells a kind of 7 or more is written on
    /// are noted as the placeable's ([`Self::stamper`]).
    pub fn stamp(&mut self, owner: u32, patch: &WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, kind) in self.footprint(patch, at, facing) {
            if self.kind(row, column) < 8 {
                self.set_kind(row, column, kind);
                if kind >= 7 {
                    self.stampers.insert((row, column), owner);
                }
            }
        }
    }

    /// A placeable's patch for a state put on the grid and recorded (`patch` none when the state has none: recorded alone).
    pub fn stamp_placeable(&mut self, owner: u32, stamp: PlaceableStamp, patch: Option<&WalkPatch>) {
        if let Some(patch) = patch {
            self.stamp(owner, patch, stamp.at, stamp.facing);
        }
        self.placeables.insert(owner, stamp);
    }

    /// A placeable's recorded patch taken out (`patch`, the recorded state's, none when it had none), and its record.
    pub fn unstamp_placeable(&mut self, owner: u32, patch: Option<&WalkPatch>) {
        if let Some(stamp) = self.placeables.remove(&owner)
            && let Some(patch) = patch
        {
            self.unstamp(owner, patch, stamp.at, stamp.facing);
        }
    }

    /// Adds 1 to a cell's placeable counter, to 3 at most (`Grid::AddPlaceableCounter` 0x00A490B0): bits 4-5 alone
    /// (`AND AL, 0x30` and the `XOR` back at 0x00A490F8), the kind and the ring untouched; nothing off the grid
    /// (0x00A490BD-0x00A490D3) or on a grid holding no cells (its array null, 0x00A490B4).
    fn add_counter(&mut self, row: i32, column: i32) {
        if let Some(b) = self.index(row, column).and_then(|i| self.bytes.get_mut(i)) {
            let n = ((*b >> 4) & 3).saturating_add(1).min(3);
            *b = (*b & !0x30) | (n << 4);
        }
    }

    /// Takes 1 off a cell's placeable counter, to 0 at least (`Grid::RemovePlaceableCounter` 0x00A49110): bits 4-5 alone
    /// (`AND AL, 0x30` and the `XOR` back at 0x00A49155), the kind and the ring untouched; nothing off the grid
    /// (0x00A4911D-0x00A49133) or on a grid holding no cells (its array null, 0x00A49114).
    fn remove_counter(&mut self, row: i32, column: i32) {
        if let Some(b) = self.index(row, column).and_then(|i| self.bytes.get_mut(i)) {
            let n = ((*b >> 4) & 3).saturating_sub(1);
            *b = (*b & !0x30) | (n << 4);
        }
    }

    /// `CCPlaceable::ForScript_SetTrapDetected` (0x0074FBD0) on this grid: nothing when the flag is the one the grid last
    /// saw and `force` is clear (0x0074FBDD, 0x0074FBE5); else the flag is kept (0x0074FBE7) and, any value but 0
    /// (0x0074FBF4), the trap counted ([`Self::count_trap`]'s stamp, 0x0074FBF8), a value of 0 lifted
    /// ([`Self::uncount_trap`]'s, 0x0074FC02). So a flag changed from one value other than 0 to another is counted again, and
    /// a forced one is applied whatever the grid saw. `UpdateGlow` (0x0074FBED) is the host's, read from the state.
    pub fn for_script_set_trap_detected(
        &mut self,
        owner: u32,
        detected: i32,
        force: bool,
        patch: Option<&WalkPatch>,
        at: Vec2,
        facing: Vec2,
    ) {
        if !force && self.trap_detected_value(owner) == detected {
            return;
        }
        if detected != 0 {
            self.trap_detected.insert(owner, detected);
            self.stamp_trap_patch(patch, at, facing);
        } else {
            self.trap_detected.remove(&owner);
            self.unstamp_trap_patch(patch, at, facing);
        }
    }

    /// `CCPlaceable::RestoreState` (0x007500D0) on this grid: `ForScript_SetTrapDetected(+0x5EC, 1)`, the placeable's own
    /// flag applied with force, whatever this grid saw: a flag other than 0 counted again, a flag of 0 lifted again (one off
    /// its current patch's cells, to the floor of 0, a count another trap or an area of effect made there too). It is the
    /// placeable's slot 0x158, which runs on every object of each area as the areas are restored
    /// (`CCArea::RestoreStateOnObjects` 0x0067C0D0, CALL at 0x0067C126, down the area's list of objects; from
    /// `CCModule::OnGameLoaded` 0x005FE900 and `GameModeLoading::UpdateAreaListSwap` 0x006C8800): that call is this one.
    /// The other, on an object made from a template (`CreateObjectFromTemplate`, CALL at 0x00686320), comes before the
    /// object's SetLocation (0x00686370): its area (+0x254) is still the constructor's none (0x006998D6), so
    /// `StampPlaceablePatch` finds no grid (0x00A46E86) and no grid is touched: that one is not made here.
    /// `UpdateGlow` (0x0074FBED) is not this grid's: the glow is drawn from the object's `trap_detected` state, which the
    /// restore leaves as it is.
    pub fn restore_state(&mut self, owner: u32, detected: i32, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.for_script_set_trap_detected(owner, detected, true, patch, at, facing);
    }

    /// A trap detected (`CCPlaceable::ForScript_SetTrapDetected` 0x0074FBD0 with a new flag of 1 -> `StampTrapPatch`
    /// 0x0074E5E0 -> `StampPlaceablePatch` 0x00A46E60, mode 0): one is added for every cell of the patch's rectangle,
    /// whatever the patch holds there and whatever kind the level's cell is, the patch turned to the facing; cells falling
    /// into one grid cell count each (to 3). The kind is not touched. `patch` is the placeable's current state's, at its
    /// current place (+0x658, +0x120, +0x130): none where the state has none (0x0074E5E0's bounds and null tests), and
    /// then the flag is applied with nothing counted. A flag already applied is not applied again (0x0074FBDC).
    pub fn count_trap(&mut self, owner: u32, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.for_script_set_trap_detected(owner, 1, false, patch, at, facing);
    }

    /// A trap undetected (0x0074FBD0 with a new flag of 0 -> `CCPlaceable::UnstampTrapPatch` 0x0074E640 -> 0x00A46E60,
    /// mode 1, the PUSH 1 at 0x0074E664): one off for every cell of the patch the placeable has now, at the place and
    /// facing it has now (0x0074E65C: the patch from the current +0x658, the position +0x120 and orientation +0x130), not
    /// what was counted; nothing where the state has none (0x0074E64D). No record says whether the count is still on: a
    /// trap that sprang (0x0074F900, its own removal) takes it off a second time, to the floor of 0.
    pub fn uncount_trap(&mut self, owner: u32, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.for_script_set_trap_detected(owner, 0, false, patch, at, facing);
    }

    /// `StampTrapPatch` (0x0074E5E0) itself: mode 0 over the patch, where there is one.
    fn stamp_trap_patch(&mut self, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        let Some(patch) = patch else { return };
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.add_counter(row, column);
        }
    }

    /// A trap sprung (`RaiseTrapTriggeredEvent` 0x0074F900, whose first act is `UnstampTrapPatch`, CALL 0x0074F925): the
    /// count taken off the placeable's current patch and place, the detected flag left as it is
    /// ([`crate::game::traps::raise_trap_triggered_event`]).
    pub fn spring_trap(&mut self, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.unstamp_trap_patch(patch, at, facing);
    }

    /// `UnstampTrapPatch` (0x0074E640) itself: mode 1 over the patch, unconditionally where there is one (0x0074E664).
    fn unstamp_trap_patch(&mut self, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        let Some(patch) = patch else { return };
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.remove_counter(row, column);
        }
    }

    /// An area of effect at a location put on this grid (`CCAreaOfEffectObject::SetLocation` 0x007E60D0,
    /// 0x007E62D7-0x007E63B5): from the cell its centre `at` is in (`ColumnOfPoint` 0x00A49440 and `RowOfPoint` 0x00A49410,
    /// [`Self::point_cell`]) out `reach` cells each way, the radius plus [`AOE_MARK_PAD`] truncated (`_ftol2_sse` at
    /// 0x007E62FF) and one more (0x007E6304). Column by column (the outer loop, 0x007E63AA) and row by row within
    /// (0x007E6395), each cell whose position (`CellPosition` 0x00A49B70, no trace) `holds` (its slot 0x180,
    /// `ContainsPoint`) gets one on its placeable counter (`AddPlaceableCounter` 0x00A490B0) and is kept, a cell off the
    /// grid too (its count changes nothing). One already on the grid is not put on again.
    pub fn mark_area_of_effect(&mut self, owner: u32, at: Vec3, radius: f32, holds: impl Fn(Vec3) -> bool) {
        if self.areas_of_effect.contains_key(&owner) {
            return;
        }
        let (row, column) = self.point_cell(at.xy());
        let reach = (f64::from(radius) + f64::from(AOE_MARK_PAD)) as i32 + 1;
        let mut cells = Vec::new();
        for c in column - reach..=column + reach {
            for r in row - reach..=row + reach {
                if holds(self.cell_position(r, c)) {
                    self.add_counter(r, c);
                    cells.push((r, c));
                }
            }
        }
        self.areas_of_effect.insert(owner, cells);
    }

    /// An area of effect taken out of its area (`CCAreaOfEffectObject::RemoveFromArea` 0x007E5670, 0x007E56BB-0x007E573D):
    /// each cell it kept popped from the back and one taken off its counter (`RemovePlaceableCounter` 0x00A49110).
    /// Nothing for one not on this grid.
    pub fn unmark_area_of_effect(&mut self, owner: u32) {
        for (r, c) in self
            .areas_of_effect
            .remove(&owner)
            .unwrap_or_default()
            .into_iter()
            .rev()
        {
            self.remove_counter(r, c);
        }
    }

    /// Whether an area of effect is on this grid (counted, though it may have held no cell).
    pub fn area_of_effect_marked(&self, owner: u32) -> bool {
        self.areas_of_effect.contains_key(&owner)
    }

    /// The areas of effect on this grid, in no order.
    pub fn areas_of_effect_marked(&self) -> Vec<u32> {
        self.areas_of_effect.keys().copied().collect()
    }

    /// The cells an area of effect counted on this grid, as (row, column), in the order it counted them; none for one not
    /// on it.
    pub fn area_of_effect_cells(&self, owner: u32) -> &[(i32, i32)] {
        self.areas_of_effect.get(&owner).map_or(&[], Vec::as_slice)
    }

    /// A cell's placeable counter (bits 4-5), 0 off the grid.
    pub fn placeable_count(&self, row: i32, column: i32) -> u8 {
        self.placeable_counter(row, column)
    }

    /// Whether this grid has applied a trap's detected flag.
    pub fn trap_detected(&self, owner: u32) -> bool {
        self.trap_detected.contains_key(&owner)
    }

    /// A trap's detected flag as this grid last applied it, 0 where it has applied none.
    pub fn trap_detected_value(&self, owner: u32) -> i32 {
        self.trap_detected.get(&owner).copied().unwrap_or(0)
    }

    /// What a placeable's patch on this grid was stamped with, none when it has none here.
    pub fn placeable_stamp(&self, owner: u32) -> Option<PlaceableStamp> {
        self.placeables.get(&owner).copied()
    }

    /// The placeables with a patch recorded on this grid.
    pub fn stamped_placeables(&self) -> impl Iterator<Item = u32> + '_ {
        self.placeables.keys().copied()
    }

    /// The placeable whose patch stamped a cell (its door's, a chest's), none for a cell of the level's own.
    pub fn stamper(&self, row: i32, column: i32) -> Option<u32> {
        self.stampers.get(&(row, column)).copied()
    }

    /// A placeable's patch taken out as it leaves a state (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 1): a level
    /// cell of kind 8 (0x00A46DE8) or 7 (0x00A46DF5) under any of its cells is made 1 (`PUSH 0x1` at 0x00A46DF9), whatever
    /// the patch holds there.
    pub fn unstamp(&mut self, owner: u32, patch: &WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            if matches!(self.kind(row, column), 7 | 8) {
                self.set_kind(row, column, 1);
            }
            if self.stampers.get(&(row, column)) == Some(&owner) {
                self.stampers.remove(&(row, column));
            }
        }
    }

    pub fn walkable_count(&self) -> usize {
        self.bytes.iter().filter(|b| (*b & 0x0F) < 5).count()
    }

    /// `Pathfinding::Grid::CanStep` (0x00A455C0): a step from one cell onto another, both (row, column). The from cell's kind
    /// is under 9 (on the grid, 0x00A455D5), the to cell's under 8 (no wall, 0x00A455EA), and their height difference
    /// (`CellHeightDifference` 0x00A49320) at most [`STEP_HEIGHT`] (0x00A455FD-0x00A45608: the x87 test passes on less or
    /// equal, fails on greater or unordered, so a grid without heights, whose difference is infinite, allows no step).
    pub fn can_step(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        self.kind(from.0, from.1) < OFF_GRID
            && self.kind(to.0, to.1) < KIND_WALL
            && self.height_difference(from, to) <= STEP_HEIGHT
    }

    /// `Pathfinding::Grid::CanStepCoarse` (0x00A49BF0): a step the coarse level's flood takes, both cells (row, column).
    /// Both kinds under 9 (0x00A49C05, 0x00A49C1A; off the grid is 9) and their height difference
    /// (`CellHeightDifference` 0x00A49320) at most [`STEP_HEIGHT`] (the float at 0x00B59314; `TEST AH, 0x41` / `JP` at
    /// 0x00A49C35 passes on less or equal and fails on greater or unordered, so a grid without heights allows none).
    pub fn can_step_coarse(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        self.kind(from.0, from.1) < OFF_GRID
            && self.kind(to.0, to.1) < OFF_GRID
            && self.height_difference(from, to) <= STEP_HEIGHT
    }

    /// The fine search's step rule: [`Self::can_step`] (0x00A455C0); a wide mover will not step onto a crowded cell
    /// (0x00A461A0); a diagonal is taken only if both its orthogonal neighbours were accepted (by this same test) and
    /// neither is of kind 7 (GetSuccessors 0x00A461A0, DAOLib dev/PATHFINDING.md).
    fn step_ok(&self, from: (i32, i32), to: (i32, i32), m: Mover, wide: bool) -> bool {
        let (dr, dc) = (to.0 - from.0, to.1 - from.1);
        self.can_step(from, to)
            && !(wide && m.is_wide(get_cell_size(Some(self))) && self.crowd_counter(to.0, to.1) != 0)
            && !(dr != 0
                && dc != 0
                && (self.kind(from.0 + dr, from.1) == 7
                    || self.kind(from.0, from.1 + dc) == 7
                    || !self.step_ok(from, (from.0 + dr, from.1), m, wide)
                    || !self.step_ok(from, (from.0, from.1 + dc), m, wide)))
    }

    /// The fine search's cost of a step onto a cell (0x00A45AA0; DAOLib's dev/PATHFINDING.md section 11, "the penalties'
    /// switch"): an orthogonal step 1, a diagonal 1.5, and then, unless the environment's penalties-off byte (+8) is set
    /// or the cell is the goal itself, the penalty terms: for a mover whose creature stamps stop it (`class != 0`) +7 for
    /// kind 5 and no crowding term; for the other class +7 for kind 6 and +3 for a cell of the crowding ring; +8 for
    /// kind 7; +1 for each of the four diagonal neighbours of kind 8 and up and +1 once if any of those four is kind 7;
    /// +2 for a placeable counter. The byte is set by a leg after a failed one (`penalties` false), together with the
    /// wide filter off ([`WalkGrid::step_ok`]), until a leg succeeds.
    fn step_cost(&self, to: (i32, i32), diagonal: bool, m: Mover, penalties: bool, goal: (i32, i32)) -> f32 {
        let (r, c) = to;
        let mut cost = if diagonal { 1.5 } else { 1.0 };
        if !penalties || to == goal {
            return cost;
        }
        let kind = self.kind(r, c);
        if kind == m.own_stamp() {
            cost += 7.0;
        }
        // The ring is a flat +3 where its counter is set (3.0 times the reader's 0 or 1, 0x00A45B14), for a non-ghost.
        if m.class == 0 && self.crowd_counter(r, c) != 0 {
            cost += 3.0;
        }
        if kind == 7 {
            cost += 8.0;
        }
        let diagonals = [(-1, -1), (-1, 1), (1, -1), (1, 1)];
        for (dr, dc) in diagonals {
            if self.kind(r + dr, c + dc) >= 8 {
                cost += 1.0;
            }
        }
        if diagonals.iter().any(|&(dr, dc)| self.kind(r + dr, c + dc) == 7) {
            cost += 1.0;
        }
        if self.placeable_counter(r, c) != 0 {
            cost += 2.0;
        }
        cost
    }

    /// The cells of the cheapest walk from one cell to another by the fine search's rules, the
    /// start's and the goal's included; none if there is none (the coarse level's 8 for an end of kind
    /// 9 or more: nothing can step from a 9 or onto one).
    #[cfg(test)]
    pub fn search(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<Vec<(i32, i32)>> {
        self.fine_search(start, goal, m, true)
            .filter(|(_, complete)| *complete)
            .map(|(cells, _)| cells)
    }

    /// [`WalkGrid::search`], and where the goal cannot be reached the cells to the nearest one that can: the fine search
    /// (0x00A555B0) ends a failed search by building its path from the best node it kept (read: the path is built from
    /// a node kept at the end, and 0x00A4D1F0 walks it, counting the failure, instead of answering 5). That node is the
    /// pushed node of the smallest heuristic, the first found among equals (lib-agent-2): the search starts with the
    /// start kept (0x00A555F1, its heuristic from the cost object's slot +8, 0x00A555FD); each node the neighbour-add
    /// pushes (0x00A552E0, sibling 0x00A55480) has the same heuristic taken (0x00A5531C) and replaces the kept node only
    /// when strictly smaller (0x00A55452-0x00A55465); on failure 0x00A54EF0 builds the path to it. The flag is whether
    /// the goal itself was reached. None for a start that is the best.
    ///
    /// The search is the engine's (lib-agent-2's pf3 section 3c):
    /// - a node is a dword: g and the heuristic each truncated to half a cell (bits 0 to 12 and 13 to 25), and the
    ///   direction code of the step that reached it (bits 26 to 29, `3 dx + dy + 4`; 0 is the start's and the
    ///   (-1, -1) step's), so f is `0.5 (g2 + h2)` (0x00A536A0);
    /// - **a change of direction costs 1.0**: a step whose code differs from its parent's, both not 0, is charged one
    ///   more (0x00A5534D to 0x00A55369), and the sum is truncated to half a cell as it is stored;
    /// - the open list is the engine's heap ([`EngineHeap`], 0x00A53700, 0x00A54B80, 0x00A54CD0); a node popped is
    ///   closed and never reopened (the node states 0x00A54B30: the pop 0x00A55160 clears bit 30 of the word, and the
    ///   loop does nothing on a closed node), an open one is relaxed (0x00A55480, its index found by 0x00A55280 and
    ///   sifted up by 0x00A54B80) only where its stored g (times 0.5) is strictly greater than the parent's g plus the
    ///   step's cost, writing the direction code and truncating g as the push does. **The relaxation adds no turn
    ///   cost**; the push's +1.0 (0x00A5534D) is the only one;
    /// - slot +8 (0x00A45AA0) is the octile distance in cells, the heuristic and the step's cost both (1 an orthogonal
    ///   step, 1.5 a diagonal); the neighbour order (0x00A461A0, which decides ties) is the one in the loop, and a
    ///   diagonal is taken only if both its orthogonal neighbours were accepted and neither is of kind 7
    ///   ([`WalkGrid::step_ok`] and the loop).
    fn fine_search(
        &self,
        start: (i32, i32),
        goal: (i32, i32),
        m: Mover,
        penalties: bool,
    ) -> Option<(Vec<(i32, i32)>, bool)> {
        self.index(start.0, start.1)?;
        self.index(goal.0, goal.1)?;
        if start == goal {
            return Some((vec![start], true));
        }
        let count = (self.columns * self.rows) as usize;
        // g in half cells (the low field), the step code, the parent: by cell.
        let mut g2 = vec![0u16; count];
        let mut code = vec![0u8; count];
        let mut came: Vec<u32> = vec![u32::MAX; count];
        let mut open = EngineHeap::with_keys(count);
        let at = |r: i32, c: i32| (r * self.columns + c) as usize;
        let estimate = |r: i32, c: i32| {
            let (dr, dc) = ((r - goal.0).abs() as f32, (c - goal.1).abs() as f32);
            dr.max(dc) + 0.5 * dr.min(dc)
        };
        // Truncated to half a cell, in a 13-bit field (0x00A552E0).
        let half = |v: f32| (v * 2.0).clamp(0.0, 4095.0) as u16;
        let start_estimate = estimate(start.0, start.1);
        open.push(HeapItem {
            f: 0.5 * f32::from(half(start_estimate)),
            g: 0.0,
            key: at(start.0, start.1),
        });
        let mut best = (start_estimate, start);
        let mut reached = false;
        let watch = Stopwatch::start(&self.clock, m.budget);
        'search: while let Some(top) = open.pop() {
            let (r, c) = ((top.key as i32) / self.columns, (top.key as i32) % self.columns);
            if (r, c) == goal {
                reached = true;
                break;
            }
            let here = f32::from(g2[top.key]) * 0.5;
            // GetSuccessors' order (0x00A461A0; the node word's high half is the column x, the low the row y):
            // (x+1, y), (x-1, y), (x, y+1), (x, y-1), then (x-1, y-1), (x+1, y-1), (x-1, y+1), (x+1, y+1). A cell here is
            // (row, column) with the row along y.
            for (dr, dc) in [(0, 1), (0, -1), (1, 0), (-1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
                'neighbour: {
                    let (nr, nc) = (r + dr, c + dc);
                    if !self.step_ok((r, c), (nr, nc), m, penalties) {
                        break 'neighbour;
                    }
                    let next = at(nr, nc);
                    let state = open.state(next);
                    if state == HeapState::Closed {
                        break 'neighbour;
                    }
                    let step = ((3 * dc + dr + 4) & 15) as u8;
                    let cost = here + self.step_cost((nr, nc), dr != 0 && dc != 0, m, penalties, goal);
                    // The push (0x00A552E0) adds the turn's 1.0; the relaxation of an open node (0x00A55480) does not, and
                    // acts only where the node's stored g (times 0.5) is strictly greater than that sum.
                    let low = if state == HeapState::Open {
                        let Some(low) = relaxed_g2(g2[next], cost) else {
                            break 'neighbour;
                        };
                        low
                    } else {
                        pushed_g2(cost, step != code[top.key] && step != 0 && code[top.key] != 0)
                    };
                    (g2[next], code[next], came[next]) = (low, step, top.key as u32);
                    let h = estimate(nr, nc);
                    let item = HeapItem {
                        f: 0.5 * f32::from(low + half(h)),
                        g: 0.5 * f32::from(low),
                        key: next,
                    };
                    if state == HeapState::Open {
                        open.relax(item);
                    } else {
                        open.push(item);
                        // The kept node, replaced on a push only by a strictly smaller heuristic (0x00A55452-0x00A55465).
                        if h < best.0 {
                            best = (h, (nr, nc));
                        }
                    }
                }
                // After each neighbour the environment's slot +0x10 asks the stopwatch (0x00A555B0): out of time, the
                // leg fails at the node it kept.
                if watch.out(&self.clock) {
                    break 'search;
                }
            }
        }
        let end = if reached { goal } else { best.1 };
        let mut cells = vec![end];
        let mut i = at(end.0, end.1);
        while came[i] != u32::MAX {
            i = came[i] as usize;
            cells.push(((i as i32) / self.columns, (i as i32) % self.columns));
        }
        cells.reverse();
        Some((cells, reached))
    }

    /// A cell's block in the first coarse level (0x00A49C70), none off the grid or without levels.
    fn block_of(&self, row: i32, column: i32) -> Option<(u32, &GridLevel)> {
        let level = self.levels.first()?;
        if row < 0 || column < 0 || row >= self.rows || column >= self.columns || level.block_cells <= 0 {
            return None;
        }
        let block = column / level.block_cells + (row / level.block_cells) * level.columns;
        Some((block as u32, level))
    }

    /// Which of its block's regions a cell is in (0x00A4BA20): a block of no entrances has none, a block of one has
    /// that one with no look at the cell, and in a block of several the region is [`Self::flood_find_region`]'s.
    pub(crate) fn region_of(&self, row: i32, column: i32) -> Option<usize> {
        let (block, level) = self.block_of(row, column)?;
        match level.blocks.get(block as usize)?.len() {
            0 => None,
            1 => Some(0),
            _ => self.flood_find_region(row, column, block),
        }
    }

    /// `Pathfinding::MapAbstraction::FloodFindRegion` (0x00A4B190): the first entrance of first-level block `block` a
    /// flood from cell (`row`, `column`) reaches. None for a cell of kind 9 or more (`IsWalkableCell` 0x00A49C50 at
    /// 0x00A4B1D2) and for one cut off from every counted entrance (0x00A4B9D4).
    ///
    /// The flood keeps to the block-sized square the cell is in, its corner the cell's row and column rounded down to
    /// a multiple of the side (0x00A4B1FA-0x00A4B21B), not `block`'s corner. It is a queue: each popped cell's place in
    /// its square (its row there times the side plus its column there, 0x00A4B216-0x00A4B219) is compared with the place
    /// of each of `block`'s entrances in its own block, in their order (the place byte at 0x00A4B329,
    /// 0x00A4B2ED-0x00A4B45A); `RegionOfCell` (0x00A4BA20), the one caller, asks with the cell's own block, where the two
    /// squares are one. An entrance there counts when it has two edges or more (0x00A4B352), or exactly one whose far
    /// end has two or more (`Neighbours` 0x00A4AB80, 0x00A4B41D); the first counted one is the answer. Then the cell's
    /// neighbours below, above, left and right, in that order (0x00A4B460, 0x00A4B5C2, 0x00A4B71A, 0x00A4B86B), each
    /// inside the square, not yet queued, and reached by [`Self::can_step_coarse`] (0x00A49BF0) from the popped cell,
    /// are queued and marked.
    ///
    /// Left: the exe's bounds checks on its queue, its marks and the place bytes (every CALL 0x008E11F2), which change
    /// no answer; the edge counts, the exe's over its packed edge bytes and here over the edges DAOLib kept
    /// (0x00A4B34D, see `Neighbours` 0x00A4AB80); the marks, the exe's own vector cleared on each call (0x00A4B1E4)
    /// and here a fresh one.
    pub fn flood_find_region(&self, row: i32, column: i32, block: u32) -> Option<usize> {
        let level = self.levels.first()?;
        let entrances = level.blocks.get(block as usize)?;
        if self.kind(row, column) >= OFF_GRID {
            return None;
        }
        let size = level.block_cells;
        if size <= 0 {
            return None;
        }
        let (top, left) = (size * (row / size), size * (column / size));
        let counted = |k: usize| {
            let edges = entrances[k].edges.len();
            edges > 1
                || (edges == 1 && {
                    let (to_block, to_entrance) = entrances[k].edges[0];
                    level
                        .blocks
                        .get(to_block as usize)
                        .and_then(|b| b.get(to_entrance as usize))
                        .is_some_and(|e| e.edges.len() > 1)
                })
        };
        let mut seen = vec![false; (size * size) as usize];
        let mut queue = std::collections::VecDeque::new();
        let local = |r: i32, c: i32| ((r - top) * size + (c - left)) as usize;
        let place = |e: &Entrance| ((e.row % size) * size + e.column % size) as usize;
        seen[local(row, column)] = true;
        queue.push_back((row, column));
        while let Some((r, c)) = queue.pop_front() {
            if let Some(k) = (0..entrances.len()).find(|&k| place(&entrances[k]) == local(r, c) && counted(k)) {
                return Some(k);
            }
            for (nr, nc) in [(r + 1, c), (r - 1, c), (r, c - 1), (r, c + 1)] {
                let inside = nr >= top && nr < top + size && nc >= left && nc < left + size;
                if inside && !seen[local(nr, nc)] && self.can_step_coarse((r, c), (nr, nc)) {
                    seen[local(nr, nc)] = true;
                    queue.push_back((nr, nc));
                }
            }
        }
        None
    }

    /// An entrance's parent super node (DAOLib #215, FUN_00A49D10 and FUN_00A49F00): the second level's block over the
    /// block, and the parent byte ([`Self::parent_entrance`]). None on a grid of one level, and for an entrance with no
    /// parent (its byte 0xFF, DAOLib's -1).
    fn super_node(&self, node: (u32, u8)) -> Option<(u32, u8)> {
        let parent = self.parent_entrance(node.0, node.1)?;
        let block = self.parent_block(node.0)?;
        (parent != NO_PARENT_ENTRANCE).then_some((block, parent))
    }

    /// A first-level block's parent block (`MapAbstraction::ParentBlock` 0x00A49D10): none on a grid of one level (the
    /// block records only the first level's, 0x00A49D23-0x00A49D2C). Else (column / 2) + ((columns + 1) / 2) * (row / 2)
    /// (0x00A49D34-0x00A49D63), the column and row the block's in the first level and the width the first level's
    /// columns (+4) halved rounding up (LEA EAX, [ECX + 1] at 0x00A49D44, then SAR); each halving truncates.
    fn parent_block(&self, block: u32) -> Option<u32> {
        let [first, _, ..] = self.levels.as_slice() else {
            return None;
        };
        let (column, row) = (block as i32 % first.columns, block as i32 / first.columns);
        Some((column / 2 + (first.columns + 1) / 2 * (row / 2)) as u32)
    }

    /// `MapAbstraction::ParentEntrance` (0x00A49F00): the parent byte of entrance `k` of first-level block `block`, the
    /// index of the second-level entrance over it within its parent block. Read as an unsigned byte (MOVZX at
    /// 0x00A49F54), so an entrance with no parent (DAOLib's -1) answers 0xFF. None for block -1 (0x00A49F04) and on a
    /// grid of one level (its block offsets only the first level's columns by rows, 0x00A49F0C-0x00A49F28), where the
    /// exe answers -1. The exe keeps the bytes back to front below the block's offset
    /// (`BlockOffset` 0x00A49DC0, the byte at offset - k - 1, 0x00A49F2B-0x00A49F3C); here each entrance holds its own.
    /// Left: an entrance its block does not have, where the exe reads whatever byte lies there; here it is none.
    pub fn parent_entrance(&self, block: u32, k: u8) -> Option<u8> {
        let [first, _, ..] = self.levels.as_slice() else {
            return None;
        };
        if block == u32::MAX {
            return None;
        }
        first
            .blocks
            .get(block as usize)?
            .get(k as usize)
            .map(|e| e.parent as u8)
    }

    /// `MapAbstractionSearchEnvironment::SetRouteMask` (0x00A464D0): a word for each super block, the bit
    /// `entrance & 31` set for each super node of the route (the SHL's count is taken mod 32, 0x00A46560).
    pub fn set_route_mask(route: &[(u32, u8)]) -> HashMap<u32, u32> {
        let mut mask = HashMap::new();
        for &(block, entrance) in route {
            *mask.entry(block).or_insert(0u32) |= 1u32.wrapping_shl(u32::from(entrance));
        }
        mask
    }

    /// `MapAbstractionSearchEnvironment::GetSuccessors` (0x00A45F20): the first level's neighbours of `node`, its
    /// entrance's edges in their order (`MapAbstraction::Neighbours` 0x00A4AB80). With a route mask on a grid of two
    /// levels (the mask's words and the parent level both there, 0x00A45F9F-0x00A45FD7), a neighbour is kept only when
    /// its parent block's word has the bit of its parent entrance (`ParentEntrance` 0x00A49F00, the parent byte; the
    /// shift's count mod 32, 0x00A4606E); a block with no word has none. Else every neighbour is kept. A node that is
    /// not on the level (its block out of range, or its entrance at or past the block's count, 0x00A4AB9A-0x00A4ABD6)
    /// has no neighbours. Left: a neighbour naming an entrance its block does not have, which `Neighbours` never
    /// gives on a well-formed grid; the exe reads whatever byte lies there (0x00A49F54), here it is dropped.
    pub fn get_successors(&self, node: (u32, u8), mask: Option<&HashMap<u32, u32>>) -> Vec<(u32, u8)> {
        let Some(level) = self.levels.first() else {
            return Vec::new();
        };
        let Some(from) = level.blocks.get(node.0 as usize).and_then(|b| b.get(node.1 as usize)) else {
            return Vec::new();
        };
        let edges = from.edges.iter().copied();
        let Some(mask) = mask.filter(|_| self.levels.get(1).is_some()) else {
            return edges.collect();
        };
        edges
            .filter(|&(block, entrance)| {
                let Some(parent_block) = self.parent_block(block) else {
                    return true;
                };
                self.parent_entrance(block, entrance).is_some_and(|p| {
                    mask.get(&parent_block).copied().unwrap_or(0) & 1u32.wrapping_shl(u32::from(p)) != 0
                })
            })
            .collect()
    }

    /// The octile distance in cells the coarse levels share, a diagonal costing [`COARSE_DIAGONAL`]: the diagonal steps times
    /// the double, plus the straight steps, rounded to a float once (0x00A45723-0x00A4572B, 0x00A4588C-0x00A4589C).
    fn octile(a: (i32, i32), b: (i32, i32)) -> f32 {
        let (dr, dc) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        (f64::from(dr.min(dc)) * COARSE_DIAGONAL + f64::from(dr.max(dc) - dr.min(dc))) as f32
    }

    /// A coarse step's cost onto a node (not the goal, at a distance), `cost` its octile cost so far: `side` added for a
    /// placeable counter on its cell, and again for a cell of kind over 7, of kind 6, or crowded, each added and rounded to a
    /// float in turn (the first level's slot 2, 0x00A457E0, with `side` twice the block's cells; the second level's
    /// `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670, `side` twice `SuperBlockCells`, 0x00A457C0 and 0x00A4575B,
    /// each `FSTP float` at 0x00A4576E and 0x00A457CE). Only the first level also minds a wide mover's neighbours
    /// (`neighbours`, 0x00A45A3E); the second level's has no neighbour scan (0x00A45670 to 0x00A457DD).
    fn coarse_penalty(&self, cost: f32, at: (i32, i32), side: f32, m: Mover, neighbours: bool) -> f32 {
        let mut cost = cost;
        if self.placeable_counter(at.0, at.1) != 0 {
            cost += side;
        }
        let kind = self.kind(at.0, at.1);
        // A wide mover (path +0x8D, [`Mover::is_wide`]) also minds any of the 8 neighbours being kind 8 or more
        // (0x00A45A3E, DAOLib's dev/PATHFINDING.md section 10), so a door leaf's cells beside an entrance turn it away.
        let beside = neighbours
            && m.is_wide(get_cell_size(Some(self)))
            && (-1..=1).any(|dr| (-1..=1).any(|dc| (dr, dc) != (0, 0) && self.kind(at.0 + dr, at.1 + dc) >= 8));
        if kind > 7 || kind == 6 || self.crowd_counter(at.0, at.1) != 0 || beside {
            cost += side;
        }
        cost
    }

    /// A cell as the second level's place byte holds it (0x00A4A8E0, lib-agent-2's pf3 section 1b): in sixteenths of
    /// the super block `block`, the column the high nibble and the row the low, truncated; read back (0x00A49F70) as
    /// the block's corner plus the side times the nibble over 16. The corner and side are [`Self::super_block_corner`]'s,
    /// as both functions take them. (The engine truncates real coordinates; the cell's own are used here: a cell is a
    /// fraction of a nibble's width at most.)
    pub fn super_place(&self, block: u32, cell: (i32, i32)) -> (i32, i32) {
        let Some((top, left, side)) = self.super_block_corner(block) else {
            return cell;
        };
        // 0x00A4A9D8 `AND BL, 0xf` and 0x00A4A9DB `SHL AL, 0x4`: each nibble is the truncated sixteenth's low four bits, so a
        // cell off its block wraps round it (no clamp; the bounds test at 0x00A4A9CD is the byte's index alone).
        let nibble = |v: i32| (16 * v / side) & NIBBLE_MASK;
        (
            top + side * nibble(cell.0 - top) / 16,
            left + side * nibble(cell.1 - left) / 16,
        )
    }

    /// `Pathfinding::MapAbstraction::SuperBlockCells` (0x00A49CB0): a second-level block's side in cells, twice the first
    /// level's (`MOV EAX, [ECX]` / `ADD EAX, EAX`); 0 on a grid with no coarse level.
    pub fn super_block_cells(&self) -> i32 {
        self.levels.first().map_or(0, |first| first.block_cells * 2)
    }

    /// A super block's top row, left column and side in cells, as `SuperEntranceCell` (0x00A49F70) and
    /// `OverrideSuperEntrancePlace` (0x00A4A8E0) take them. The super blocks are as wide as the first level's columns
    /// halved, rounding up (0x00A49FB1-0x00A49FC5, `ADD 1` then a signed halving), not the second level's own columns.
    /// The corner is the block's column and row there, times [`Self::super_block_cells`] (0x00A4A03D-0x00A4A070).
    /// None on a grid of one level.
    pub fn super_block_corner(&self, block: u32) -> Option<(i32, i32, i32)> {
        let [first, _, ..] = self.levels.as_slice() else {
            return None;
        };
        let (wide, side) = ((first.columns + 1) / 2, self.super_block_cells());
        let block = block as i32;
        Some((block / wide * side, block % wide * side, side))
    }

    /// `Pathfinding::MapAbstraction::SuperEntranceCell` (0x00A49F70): the place of entrance `k` of super block
    /// `block`, as (row, column); the exe's first out is the column and its second the row. The exe decodes the
    /// entrance's place byte: the column's sixteenth in the high nibble and the row's in the low (0x00A49FEE-0x00A4A030),
    /// each as the super block's corner plus [`Self::super_block_cells`] times the nibble over 16, truncated
    /// (0x00A4A042-0x00A4A079). DAOLib's grid reader decodes the same way when it reads the file, so a second-level
    /// entrance's cell already is that place. A block past the second level's (its index in the block offsets at or
    /// past their count, 0x00A49F7A-0x00A49F96, so every block on a grid of one level) gives (0, 0).
    /// Left: an entrance its block does not have, where the exe reads whatever byte lies there; here it is (0, 0).
    pub fn super_entrance_cell(&self, block: u32, k: u8) -> (i32, i32) {
        self.levels
            .get(1)
            .and_then(|second| second.blocks.get(block as usize)?.get(k as usize))
            .map_or((0, 0), |e| (e.row, e.column))
    }

    /// `Pathfinding::MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670): the second level's cost of a step between two
    /// super nodes at their places `from` and `to` (row, column; `SuperEntranceCell` 0x00A49F70, its first out the column,
    /// its second the row). The octile distance ([`Self::octile`]); and, onto a node that is not the goal
    /// (`onto_goal`, 0x00A4571F) and at a distance (0x00A4573B-0x00A45742), twice [`Self::super_block_cells`] more for a
    /// placeable counter on the `to` cell (0x00A4574F) and again for a kind over 7, a kind 6 or a crowd ring on it
    /// (0x00A45783-0x00A457AF), with no neighbour scan ([`Self::coarse_penalty`]).
    pub fn map_super_abstraction_cost(&self, from: (i32, i32), to: (i32, i32), onto_goal: bool) -> f32 {
        let cost = Self::octile(from, to);
        if onto_goal || cost == 0.0 {
            return cost;
        }
        let side = (self.super_block_cells() * 2) as f32; // ADD EAX, EAX at 0x00A45760 and 0x00A457C0
        // 0x00A45670 has no neighbour scan, so any mover gives the same cost.
        self.coarse_penalty(cost, to, side, Mover::default(), false)
    }

    /// The second level's route between two super nodes (0x00A4D8E0 over MapSuperAbstractionSearchEnvironment, vtable
    /// 0xB592CC, with the generic A* 0x00A53440): a step costs the octile distance in cells (the diagonal the
    /// square root of two, the double 0xB55040, not the fine level's 1.5) between the nodes' places with
    /// [`Self::coarse_penalty`] (the side twice `SuperBlockCells`, 0x00A49CB0, without the neighbour scan), and the A* weighs the estimate,
    /// the same distance to the goal: f = g + 1.2 h (0x00A53394, the double 0xAFEBC0). A second-level entrance's place
    /// is its own cell; the start's and goal's nodes are the entrances of their parent blocks with their places
    /// overwritten for the search (0x00A4A8E0, undone by 0x00A4A3B0, pf3 section 1): no node or edge is added, the place
    /// byte takes the real cell in sixteenths of the super block ([`Self::super_place`]), and the estimate is to the
    /// goal's place so moved.
    fn super_route(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
        m: Mover,
    ) -> Option<Vec<(u32, u8)>> {
        let second = self.levels.get(1)?;
        let (start, goal) = (self.super_place(from.0, start), self.super_place(to.0, goal));
        let place = |n: (u32, u8)| {
            if n == from {
                start
            } else if n == to {
                goal
            } else {
                self.super_entrance_cell(n.0, n.1)
            }
        };
        coarse_astar(
            from,
            to,
            |n| second.blocks[n.0 as usize][n.1 as usize].edges.clone(),
            |a, b| self.map_super_abstraction_cost(place(a), place(b), b == to),
            |n| Self::octile(place(n), goal),
            m.budget,
            &self.clock,
        )
    }

    /// MapAbstraction::FindChildEntrance (0x00A4A080): the first level's entrance under a super node, in the child blocks
    /// of its block, top left, bottom left, top right, bottom right in that order, the first entrance whose parent is the
    /// node's entrance. Where the first level's columns are odd and `goal_block` (the goal's first-level block, which
    /// the caller 0x00A4D8E0 passes in as `*outBlock`, read at 0x00A4A0D6-0x00A4A0E9) is in the last column, only the
    /// left two are tried: the right two, from a super node in the last column, would wrap to the next row, and that
    /// test is the goal's, not the node's. A candidate block is the raw index `base + dc + dr * columns`; off the grid
    /// it has no entrances (EntranceCount, 0x00A49CC0). The base is 2 * (columns * (block / wide) + block % wide), `wide`
    /// the first level's columns halved rounding up (0x00A4A089-0x00A4A0C4), not the second level's own columns. An
    /// entrance is matched by its parent byte ([`Self::parent_entrance`], 0x00A4A124), so on a grid of one level none is.
    pub fn find_child_entrance(&self, node: (u32, u8), goal_block: u32) -> Option<(u32, u8)> {
        let first = self.levels.first()?;
        let (wide, super_block) = ((first.columns + 1) / 2, node.0 as i32);
        let base = CHILD_BLOCKS_PER_SIDE * (first.columns * (super_block / wide) + super_block % wide);
        let left_only =
            first.columns % CHILD_BLOCKS_PER_SIDE == 1 && goal_block as i32 % first.columns == first.columns - 1;
        [(0, 0), (0, 1), (1, 0), (1, 1)]
            .into_iter()
            .filter(|&(dc, _)| dc == 0 || !left_only)
            .find_map(|(dc, dr)| {
                let block = u32::try_from(base + dc + dr * first.columns).ok()?;
                let count = first.blocks.get(block as usize)?.len();
                let k = (0..count).find(|&k| self.parent_entrance(block, k as u8) == Some(node.1))?;
                Some((block, k as u8))
            })
    }

    /// `Pathfinding::MapAbstraction::OverrideEntrancePlace` (0x00A4A840): the cell an entrance of first-level block
    /// `block` stands at for a search once its place byte is overwritten with `cell` (row, column), as `EntranceCell`
    /// (0x00A49E30) reads it back. The byte is (row % side) * side + column % side, each remainder signed (IDIV at
    /// 0x00A4A8AD and 0x00A4A8BA) and the sum kept to its low byte (`IMUL byte` at 0x00A4A8B1, `ADD CL, DL` at
    /// 0x00A4A8C1); read back as the block's corner (its column block % columns, its row block / columns, times the
    /// side) plus the byte % side across and the byte / side down (0x00A49E9F-0x00A49ED4). So a cell in its block is its
    /// own place, and one off it lands where its remainders fall in the block. The exe also pushes the entrance and its
    /// old byte (+0x48) for `RestoreEntrancePlaces` (0x00A4A260) to put back; here no place is written, the override
    /// lasting only as long as the search that is handed the cell. None on a grid with no coarse level.
    pub fn override_entrance_place(&self, block: u32, cell: (i32, i32)) -> Option<(i32, i32)> {
        let first = self.levels.first()?;
        let side = first.block_cells;
        if side <= 0 || first.columns <= 0 {
            return None;
        }
        let byte = ((cell.0 % side) * side + cell.1 % side) as u8;
        let block = block as i32;
        Some((
            block / first.columns * side + i32::from(byte) / side,
            block % first.columns * side + i32::from(byte) % side,
        ))
    }

    /// A first-level node's own cell (0x00A49E30): its entrance's.
    fn node_cell(&self, node: (u32, u8)) -> (i32, i32) {
        let e = &self.levels[0].blocks[node.0 as usize][node.1 as usize];
        (e.row, e.column)
    }

    /// `Pathfinding::MapAbstractionSearchEnvironment::Cost` (0x00A457E0): the first level's cost of a step between two nodes
    /// at their cells `from` and `to` (row, column; `EntranceCell` 0x00A49E30's second out the row, its first the column),
    /// `to_block` the block of the node stepped onto. The octile distance ([`Self::octile`]); and, onto a node that is not
    /// the goal (`onto_goal`, 0x00A45896) and at a distance (0x00A458AA-0x00A458B3): 1 more where its block's entrance
    /// count is other than 1 (`EntranceCount` 0x00A49CC0, -1 for a block off the level; the double 1.0 at 0x00ADE218), then
    /// [`Self::coarse_penalty`] with the side twice the first level's block cells (0x00A458FE, 0x00A45A43) and the wide
    /// mover's neighbour scan (the environment's byte +4, 0x00A45955; `CanStepOnto` 0x00A455A0 on the eight neighbours).
    pub fn map_abstraction_cost(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        to_block: u32,
        onto_goal: bool,
        m: Mover,
    ) -> f32 {
        let mut cost = Self::octile(from, to);
        if onto_goal || cost == 0.0 {
            return cost;
        }
        let Some(level) = self.levels.first() else {
            return cost;
        };
        if level
            .blocks
            .get(to_block as usize)
            .is_none_or(|entrances| entrances.len() != 1)
        {
            cost += 1.0;
        }
        let side = (level.block_cells * 2) as f32; // ADD ECX, ECX at 0x00A458FE
        self.coarse_penalty(cost, to, side, m, true)
    }

    /// The first level's A* (0x00A53440 over MapAbstractionSearchEnvironment) between two nodes, `from_cell` and
    /// `to_cell` the cells the engine has overwritten their places with for the search (0x00A4A840, undone by
    /// 0x00A4A260; a node not overwritten is at its entrance's own cell), `mask` the route mask's words it keeps to
    /// ([`Self::set_route_mask`]; the successor function, [`Self::get_successors`], drops a neighbour whose parent
    /// entrance's bit is not set). A step costs [`Self::map_abstraction_cost`] (slot 2, 0x00A457E0); the estimate is the
    /// octile distance to the goal's cell. The route's nodes, the start first.
    ///
    /// `wide` is the environment's byte +4, which the step's neighbour scan reads (0x00A45955). The constructor
    /// (0x00A45E40) clears it (0x00A45E65), and only Setup (0x00A4D8E0) copies in the path's wide flag +0x8D
    /// (0x00A4D950). ReplanLongRoute (0x00A4DDA0) leaves it clear, so its search treats every mover as narrow.
    fn first_level_route(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        from_cell: (i32, i32),
        to_cell: (i32, i32),
        mask: Option<&HashMap<u32, u32>>,
        m: Mover,
        wide: bool,
    ) -> Option<Vec<(u32, u8)>> {
        self.levels.first()?;
        // The byte clear: no size is wide ([`Mover::is_wide`]); the step's cost reads the mover for nothing else, and
        // the search keeps its budget.
        let m = if wide { m } else { Mover { size: 0.0, ..m } };
        let place = |n: (u32, u8)| -> (i32, i32) {
            if n == from {
                from_cell
            } else if n == to {
                to_cell
            } else {
                self.node_cell(n)
            }
        };
        coarse_astar(
            from,
            to,
            |n| self.get_successors(n, mask),
            |a, b| self.map_abstraction_cost(place(a), place(b), b.0, b == to, m),
            |n| Self::octile(place(n), to_cell),
            m.budget,
            &self.clock,
        )
    }

    /// The setup of a path between two cells (0x00A4D8E0, its first two calls; lib-agent-2's pf3 section 2b):
    ///
    /// - a cell's node is its block and its region ([`Self::region_of`]); none for an end is the answer 8 and the
    ///   same node for both ends the fine search alone (7);
    /// - on a grid of two levels where the ends' parents differ, the second level is searched first (call 1, section 10
    ///   of DAOLib's dev/PATHFINDING.md): no route is no path (5, with no fallback to a flat search); of more than 5
    ///   nodes it confines the first level to the entrances whose parents it passes (the mask, 0x00A464D0);
    /// - of 26 nodes or more the first level plans to the entrance under the route's middle node only
    ///   (`route[n / 2]` of the engine's goal-first route, 0x00A4A080), the start keeping its entrance's own place
    ///   (0x00A4A840 is not called then); the rest is [`Self::replan`]'s. Shorter, the first level plans to the goal,
    ///   both ends' places overwritten by their cells.
    #[cfg(test)]
    fn plan(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Planned {
        let Some((from, to)) = self.end_nodes(start, goal) else {
            return Planned::Nowhere;
        };
        if from == to {
            return Planned::Same;
        }
        let supers = match self.super_setup(from, to, start, goal, m) {
            Some(None) => return Planned::Nowhere,
            Some(Some(route)) => route,
            None => Vec::new(),
        };
        match self.first_setup(from, to, start, goal, &supers, m) {
            Some(nodes) => Planned::Route(Plan { nodes, supers }),
            None => Planned::Nowhere,
        }
    }

    /// The ends' first-level nodes, their blocks and regions (0x00A4D8E0's head): none for an end with none (the answer 8).
    fn end_nodes(&self, start: (i32, i32), goal: (i32, i32)) -> Option<((u32, u8), (u32, u8))> {
        let ((sb, _), (gb, _)) = (self.block_of(start.0, start.1)?, self.block_of(goal.0, goal.1)?);
        let (sr, gr) = (self.region_of(start.0, start.1)?, self.region_of(goal.0, goal.1)?);
        Some(((sb, sr as u8), (gb, gr as u8)))
    }

    /// The setup's super A* (0x00A4D8E0 on a two-level grid whose ends' parents differ, with no super route yet): a call
    /// of its own, answering 4 with the route (the active byte left clear) or 5 with none. None where there is no
    /// second-level search to make (one level, or the same parent).
    fn super_setup(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
        m: Mover,
    ) -> Option<Option<Vec<(u32, u8)>>> {
        let (a, b) = (self.super_node(from)?, self.super_node(to)?);
        (a != b).then(|| self.super_route(a, b, start, goal, m))
    }

    /// The setup's first-level A* over the super route made (0x00A4D8E0's other branch, a call of its own): the route's
    /// nodes, start first; none is the answer 5. A super route of more than 5 nodes masks the first level to its corridor;
    /// of 26 or more the plan is to the entrance under its middle node, the start keeping its entrance's own place.
    fn first_setup(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
        supers: &[(u32, u8)],
        m: Mover,
    ) -> Option<Vec<(u32, u8)>> {
        let mask = (supers.len() > SUPER_MASK_OVER).then(|| Self::set_route_mask(supers));
        let (to, from_cell, to_cell) = if supers.len() > SUPER_MIDPOINT_OVER {
            // The engine's route is goal-first: its index n / 2 is, in the start-first order kept here, n - 1 - n / 2.
            let middle = self.find_child_entrance(supers[supers.len() - 1 - supers.len() / ROUTE_HALVES], to.0)?;
            (middle, self.node_cell(from), self.node_cell(middle))
        } else {
            // Both ends' places overwritten by their cells (0x00A4A840).
            (
                to,
                self.override_entrance_place(from.0, start)?,
                self.override_entrance_place(to.0, goal)?,
            )
        };
        // Setup's environment carries the path's wide flag (0x00A4D950).
        self.first_level_route(from, to, from_cell, to_cell, mask.as_ref(), m, true)
    }

    /// The rest of a long route (0x00A4DDA0, run on the driver's 10th call when the super route has 26 nodes or
    /// more; pf3 section 2c): the last two nodes of the half route are dropped, the first level plans again from the
    /// new tail to the goal's node with the goal's place overwritten by its cell (the tail keeps its entrance's), kept
    /// to the super nodes between the tail's parent and the goal, and what it finds is appended without the node that
    /// joins; a plan that fails appends nothing.
    ///
    /// Its answer (`ReplanLongRoute` 0x00A4DDA0): 4 once planned, whether or not the search found the rest (its result is
    /// not tested); 8 for a goal with no region, before anything is dropped; 5 for a goal with no block, after the two
    /// nodes are dropped. True for the 4.
    fn replan(&self, nodes: &mut Vec<(u32, u8)>, supers: &[(u32, u8)], goal: (i32, i32), m: Mover) -> bool {
        let Some(gr) = self.region_of(goal.0, goal.1) else {
            return false;
        };
        let block = self.block_of(goal.0, goal.1).map(|(b, _)| b);
        nodes.pop();
        nodes.pop();
        let Some(gb) = block else {
            return false;
        };
        // The engine takes the half route's back() with no test; a route of 26 super nodes or more leaves it nodes.
        let Some(&tail) = nodes.last() else {
            return true;
        };
        // The super route in the order the engine keeps it, goal-first, up to the tail's parent; ours is start-first.
        let corridor = match self.super_node(tail).and_then(|s| supers.iter().position(|n| *n == s)) {
            Some(k) => Self::set_route_mask(&supers[k..]),
            None => Self::set_route_mask(supers),
        };
        let to = (gb, gr as u8);
        // The goal's place overwritten by its cell (0x00A4A840), the tail at its entrance's own. The environment's wide
        // byte is left as its constructor set it (0x00A45E40: clear), so the search is a narrow mover's.
        let goal_place = self.override_entrance_place(gb, goal).unwrap_or(goal);
        if let Some(rest) =
            self.first_level_route(tail, to, self.node_cell(tail), goal_place, Some(&corridor), m, false)
        {
            for node in rest {
                if nodes.last() != Some(&node) {
                    nodes.push(node);
                }
            }
        }
        true
    }

    /// The coarse route between two cells as cells (see [`Self::plan`]): a cell for each node, the start's and
    /// goal's own cells for the first and the last where the plan is to the goal.
    #[cfg(test)]
    pub(crate) fn coarse_route(&self, start: (i32, i32), goal: (i32, i32)) -> Coarse {
        match self.plan(start, goal, Mover::default()) {
            Planned::Nowhere => Coarse::Nowhere,
            Planned::Same => Coarse::Same,
            Planned::Route(plan) => {
                let midway = plan.supers.len() > SUPER_MIDPOINT_OVER;
                let last = plan.nodes.len() - 1;
                let cells = plan
                    .nodes
                    .iter()
                    .enumerate()
                    .map(|(i, &n)| match i {
                        0 if !midway => start,
                        i if i == last && !midway => goal,
                        _ => self.node_cell(n),
                    })
                    .collect();
                if midway {
                    Coarse::Midway(cells)
                } else {
                    Coarse::Route(cells)
                }
            }
        }
    }

    /// RequestPath's search (0x00A4E1B0 and 0x00A4D1F0) between two cells, its driver's calls run to the end: the coarse
    /// plan, then the legs and the smoothing passes one a call, as [`Driver::step`] says (lib-agent-2's pf3 section 2).
    #[cfg(test)]
    pub fn search_route(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<Found> {
        let mut driver = Driver::new(start, goal, None, m, true);
        let mut first_leg = 0;
        loop {
            let slice = driver.step(self, m, None, false);
            if first_leg == 0 && slice != Slice::Searching {
                first_leg = driver.calls;
            }
            match slice {
                Slice::NoPath => return None,
                Slice::Barred(cell) => {
                    return Some(Found {
                        cells: driver.cells,
                        complete: false,
                        barred: Some(cell),
                        calls: driver.calls,
                        first_leg,
                    });
                }
                Slice::Done { complete } => {
                    return Some(Found {
                        cells: driver.cells,
                        complete,
                        barred: None,
                        calls: driver.calls,
                        first_leg,
                    });
                }
                Slice::Searching | Slice::Partial => {}
            }
        }
    }

    /// How many cells short of a leg's end the commit stops (0x00A4D4A5 to 0x00A4D4CB): 0 unless the turn from the leg
    /// (its start to its end) to the next entrance is sharp ([`corner_is_sharp`], 0x00A4C140); then the run of cells
    /// at the leg's end that are in its end's block, halved, and halved again if the angle at the end is obtuse
    /// (0x00A4BAA0). `path` is start-first.
    fn corner_cut(&self, path: &[(i32, i32)], next: (i32, i32)) -> usize {
        let (p1, p2) = (path[0], path[path.len() - 1]);
        if !corner_is_sharp(p1, p2, next) {
            return 0;
        }
        let block = self.block_of(p2.0, p2.1).map(|b| b.0);
        let mut cut = 0;
        for (k, &(r, c)) in path.iter().rev().enumerate().skip(1) {
            if self.block_of(r, c).map(|b| b.0) != block {
                break;
            }
            cut = k;
        }
        cut >>= 1;
        if corner_is_obtuse(p1, p2, next) {
            cut >>= 1;
        }
        cut
    }

    /// The ends a RequestPath call settles when no search is under way (the goal's IsFree at 0x0073EC56 and NearestFree at 0x0073ECB3, the
    /// start's IsFree at 0x0073ECD2, FanSearch at 0x0073ECF5 and NearestFree at 0x0073ED20): a goal that is not free takes NearestFree within
    /// [`GOAL_REACH`] back toward the start (none found, it stays); a start that is not free takes the fan search within
    /// [`START_REACH`] toward the goal (the path's start alone changes), else NearestFree within the same (the creature is
    /// moved there: the third), else stays. The start, the goal and the creature's new place.
    ///
    /// Each candidate of those searches is IsLocationSafe's (`scene` and `probe`, [`WalkGrid::is_location_safe_in`]): free,
    /// and the one diagonal ray over the footprint clear of the level's shapes and the placeables' (a shut door's) and of the
    /// `probe`'s creatures; the fan search's candidate also needs the segment from the start to it clear
    /// ([`Scene::segment_clear_except_creatures`], FanSearch 0x0073DF70), so a start against a shut door is not given a spot
    /// across it. With no scene the rays pass.
    fn request_ends(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        rng: &mut Randoms,
        scene: Option<&dyn Scene>,
        probe: &SafeProbe,
    ) -> (Vec2, Vec2, Option<Vec2>) {
        let (mut start, mut goal) = (from, to);
        // The way from the start to the goal, made a unit by `Vector3::Normalized` (0x00451A30 at 0x0073EC32): (1, 0) where
        // the two are one point.
        let dir = (goal - start).normalized();
        // IsLocationSafe's ray at a candidate, at the grid's height there (NearestFree's candidates' z is GetGridHeightAt).
        let safe = |p: Vec2| self.is_location_safe_in(scene, p.extend(self.grid_height_at(p)), probe); // CALL 0x0073E9C5
        if !self.is_free(goal, m.stamp_radius()) {
            // The result of NearestFree is ignored by RequestPath when it finds nothing.
            if let Some(g) = self.nearest_free_with(goal, -dir, GOAL_REACH, m, &safe) {
                goal = g;
            }
        }
        let mut moved_start = None;
        if !self.is_free(start, m.stamp_radius()) {
            let from_start = start;
            let line = |p: Vec2| {
                scene.is_none_or(|g| {
                    g.segment_clear_except_creatures(
                        from_start.extend(self.grid_height_at(from_start)), // CALL 0x0073E1C4
                        p.extend(self.grid_height_at(p)),                   // CALL 0x0073E2B1
                    )
                })
            };
            // FanSearch tests IsLocationSafe with the candidate at the start's own grid height (0x0073E022).
            let fan_safe = |p: Vec2| {
                self.is_location_safe_in(scene, p.extend(self.grid_height_at(from_start)), probe) // CALL 0x0073E022
            };
            if let Some(s) = self.fan_search_with(start, dir, START_REACH, m, rng, &fan_safe, &line) {
                start = s;
            } else if let Some(s) = self.nearest_free_with(start, dir, START_REACH, m, &safe) {
                start = s;
                moved_start = Some(s);
            }
        }
        (start, goal, moved_start)
    }

    /// Whether a RequestPath call settles an end with the rays ([`WalkGrid::request_ends`]): no search has answered or is under
    /// way, and the start or the goal is not free (0x0073EC5D, 0x0073ECD9). The caller builds the probe only then.
    pub fn ends_need_rays(&self, search: &Option<PathSearch>, from: Vec2, to: Vec2, m: Mover) -> bool {
        !search.as_ref().is_some_and(|s| s.found() || s.under_way())
            && !(self.is_free(to, m.stamp_radius()) && self.is_free(from, m.stamp_radius()))
    }

    /// One RequestPath call (CCObject::RequestPath 0x0073EA80) for a creature's walk, its search kept in `search` between
    /// calls ([`PathSearch`]); the mover's own stamp is lifted in place by the caller about the call (LiftObstacle
    /// 0x00A627D0 at 0x0073ED63, PlaceObstacle 0x006A3BC0 at 0x0073EF7B, whatever the answer):
    ///
    /// - a search that has answered 1 answers 1 at once and does nothing (0x0073EAFD);
    /// - a call that finds no search under way ([`PathSearch::under_way`], 0x0073D6E0) settles the ends
    ///   ([`WalkGrid::request_ends`]) and starts a search; one under way keeps its ends;
    /// - the straight walk of the ends ([`WalkGrid::direct`], 0x00A626F0) is tried on every call: passing, the answer is 1
    ///   with the two points (0x00A62F30 clears the path first);
    /// - else one call of the driver (0x00A62640 -> 0x00A4E1B0), `follower` the walker's next waypoint along the path the
    ///   last call gave it ([`Driver::step`]), the far-goal byte taken first from `far` and the search's goal
    ///   (`MovementPath::Step` stores `IsGoalFarFromCameraFocus` 0x007C4B80 at P+0x8C): a slice of the search, each A* in it
    ///   held to the mover's budget
    ///   ([`Mover::budget`]); its 1, 2, 3, 4, 6 and 7 are the answer (0x0073EE52-0x0073EE82);
    /// - a 5 or 8 with the ends within 0.5 m of a height (0x0073EEA2, the float at 0x00B1B7B4) takes the physics line
    ///   ([`WalkGrid::walk_line`]): 1 if clear, the path cleared and made the two ends (0x0073EF0E-0x0073EF57), else 5.
    ///
    /// A start within 0.01 m of the goal answers a path of one point, which Paragon's callers read as the sub-actions' own
    /// answer 1 for a creature in reach before they call the move update (sub-actions 4, 14 and 15: slot 33 or the band
    /// 0x007A3090, DAOLib dev/PATHFINDING.md "Every walk's search").
    pub fn request(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec2,
        to: Vec2,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        scene: Option<&dyn Scene>,
        probe: Option<&SafeProbe>,
        rng: &mut Randoms,
    ) -> Request {
        self.request_with(search, from, to, m, follower, far, true, scene, probe, rng)
    }

    /// [`WalkGrid::request`], with the engine's smoothing or, off, the search's cells as they are (the survey's raw
    /// measure in doors.rs).
    fn request_with(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec2,
        to: Vec2,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        smooth: bool,
        scene: Option<&dyn Scene>,
        probe: Option<&SafeProbe>,
        rng: &mut Randoms,
    ) -> Request {
        if search.as_ref().is_some_and(PathSearch::found) {
            return Request {
                answer: Answer::Found,
                moved_start: None,
            };
        }
        let mut moved_start = None;
        if !search.as_ref().is_some_and(PathSearch::under_way) {
            // The mover's own radius when the caller has no probe (no other creature's controller in the ray): IsLocationSafe's
            // s is the controller's +4 (0x0073DEA1), the stamp radius (0x00A62730).
            // The ends are settled where no search is under way (0x0073EB91); FanSearch is called at 0x0073ECF5.
            let own = crate::world::placement::SafeProbe {
                half: m.stamp_radius(), // the controller's +4 (0x0073DEA1: [[+0x10]+4])
                ..Default::default()
            };
            let ends = self.request_ends(from, to, m, rng, scene, probe.unwrap_or(&own)); // 0x0073ECF5 FanSearch
            let (start, goal, moved) = ends;
            moved_start = moved;
            *search = Some(PathSearch::new(self, start, goal, m, smooth));
        }
        let Some(s) = search.as_mut() else {
            return Request {
                answer: Answer::NoPath,
                moved_start,
            };
        };
        let (start, goal) = (s.start, s.goal);
        let on_ground = |p: Vec2| p.extend(self.ground(p));
        let straight = || Answer::Path {
            points: vec![on_ground(start), on_ground(goal)],
            done: true,
        };
        let answer = if start.distance(goal) < 0.01 {
            // Already there: a path of one point.
            Answer::Path {
                points: vec![on_ground(start)],
                done: true,
            }
        } else if self.direct(start, goal, m) {
            straight()
        } else {
            match s.driver.step(self, m, follower, far(goal)) {
                Slice::Searching => Answer::Searching,
                Slice::Partial => Answer::Path {
                    points: s.driver.smoother.points.clone(),
                    done: false,
                },
                // The barred position RunLeg notes (0x00A4D708): the cell at `CellPosition`, no trace.
                Slice::Barred((r, c)) => Answer::Barred(self.cell_position(r, c).xy()),
                // A goal the search could not reach ends the path at the nearest cell it could, given up: the 1 all the same.
                Slice::Done { .. } => Answer::Path {
                    points: s.driver.smoother.points.clone(),
                    done: true,
                },
                // The last fallback: a straight line the physics walk test passes.
                Slice::NoPath => {
                    if self.walk_line(start, goal, m, scene) {
                        straight()
                    } else {
                        Answer::NoPath
                    }
                }
            }
        };
        if matches!(answer, Answer::Path { done: true, .. }) {
            s.found = true;
        }
        Request { answer, moved_start }
    }

    /// A path from one point of the level to another, each point on the ground; None where nothing
    /// joins them. RequestPath's order (0x0073EA80), for a mover of the default size, `scene` the level's collision for
    /// the last fallback: see [`WalkGrid::find_route_on`].
    pub fn find_path(&self, from: Vec2, to: Vec2, scene: Option<&dyn Scene>, rng: &mut Randoms) -> Option<Vec<Vec3>> {
        // A path barred by a door (answer 6) is no path here: the click's walk goes nowhere.
        self.find_route_on(from, to, Mover::default(), scene, rng)
            .filter(|r| r.barred.is_none())
            .map(|r| r.points)
    }

    /// RequestPath's calls (CCObject::RequestPath 0x0073EA80, [`WalkGrid::request`]) made one after another until the
    /// search answers other than 4 or a path not done, for a walk with no creature's search to keep and no walker
    /// following it (a click's path in a level shown without scripts, the survey in doors.rs): the path as the 1 gives it
    /// ([`Route`]); none for a 5 or 8; the 6's barred cell. No stamp is lifted here, and no creature moved: a creature's
    /// search is [`WalkGrid::request`]'s.
    ///
    /// `scene` is the level's collision, which the last fallback's physics line is cast through; none, the line is
    /// clear, as the engine's is with no physics world (0x006851D0 answers 1 when area +0x62C is null).
    pub fn find_route_on(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        scene: Option<&dyn Scene>,
        rng: &mut Randoms,
    ) -> Option<Route> {
        self.find_route_with(from, to, m, true, scene, rng)
    }

    /// [`WalkGrid::find_route_on`] with no level collision, and each call's answer kept (for tests, the grid's own and the
    /// host's).
    pub fn find_route(&self, from: Vec2, to: Vec2, m: Mover) -> Option<Traced> {
        let (mut search, mut rng) = (None, Randoms::default());
        let (mut moved_start, mut first) = (None, None);
        let mut trace: Vec<(usize, Vec<Vec3>)> = Vec::new();
        for call in 1.. {
            let request = self.request_with(&mut search, from, to, m, None, &|_| false, true, None, None, &mut rng);
            moved_start = moved_start.or(request.moved_start);
            match request.answer {
                Answer::Searching => {}
                Answer::Path { points, done } => {
                    let first = *first.get_or_insert(call);
                    if trace.last().is_none_or(|(_, last)| *last != points) {
                        trace.push((call, points.clone()));
                    }
                    if done {
                        return Some(Traced {
                            points,
                            moved_start,
                            barred: None,
                            call: first,
                            trace,
                        });
                    }
                }
                Answer::Barred(at) => {
                    return Some(Traced {
                        points: Vec::new(),
                        moved_start,
                        barred: Some(at),
                        call,
                        trace: Vec::new(),
                    });
                }
                Answer::NoPath | Answer::Found => return None,
            }
        }
        None
    }

    /// [`WalkGrid::find_route_on`], with the engine's smoothing of the points ([`crate::ai::movement::walksmooth`], 0x00A4C790) or, off,
    /// the search's cells as they are (the survey's raw measure in doors.rs).
    pub fn find_route_with(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        smooth: bool,
        scene: Option<&dyn Scene>,
        rng: &mut Randoms,
    ) -> Option<Route> {
        let mut search = None;
        loop {
            match self
                .request_with(&mut search, from, to, m, None, &|_| false, smooth, scene, None, rng)
                .answer
            {
                Answer::Searching | Answer::Path { done: false, .. } => {}
                Answer::Path { points, done: true } => return Some(Route { points, barred: None }),
                Answer::Barred(at) => {
                    return Some(Route {
                        points: Vec::new(),
                        barred: Some(at),
                    });
                }
                Answer::NoPath | Answer::Found => return None,
            }
        }
    }
}

/// `Geometry::PointWithinRadius2D` (0x004EB010): whether `a` is within `r` of `b` in x and y. The squared distance, y*y +
/// x*x + 0*0 on the x87 stack, is stored as a float (0x004EB04C) and compared with r * r unrounded (0x004EB058): at most
/// r * r is within (0x004EB05F, the JP taking greater and not a number to false).
fn point_within_radius_2d(a: Vec2, b: Vec2, r: f32) -> bool {
    let d = a - b;
    let squared = (f64::from(d.y) * f64::from(d.y) + f64::from(d.x) * f64::from(d.x)) as f32;
    f64::from(squared) <= f64::from(r) * f64::from(r)
}

/// `Geometry::SegmentIntersection2D` (0x0074BBC0): where the segment `p0`-`p1` meets the segment `q0`-`q1` in x and y.
/// The cross product of the two directions is rounded to a float (0x0074BBEF) and a zero one (parallel segments) meets
/// nothing. The two parameters, `t` along p and `u` along q, are each a numerator rounded to a float over that cross
/// product, rounded to a float (0x0074BC34, 0x0074BC4E); either outside 0 to 1 meets nothing (not a number passes, as
/// the x87 compares do). The point is `p0 + t (p1 - p0)`, each axis rounded to a float. The x87's extended intermediates
/// are f64 here.
pub fn segment_intersection_2d(p0: Vec2, p1: Vec2, q0: Vec2, q1: Vec2) -> Option<Vec2> {
    let f = |v: f32| f64::from(v);
    let (dpx, dpy) = (f(p1.x) - f(p0.x), f(p1.y) - f(p0.y));
    let (dqx, dqy) = (f(q1.x) - f(q0.x), f(q1.y) - f(q0.y));
    let cross = (dpx * dqy - dqx * dpy) as f32;
    if cross == 0.0 {
        return None;
    }
    let (e, g) = (f(p0.y) - f(q0.y), f(p0.x) - f(q0.x));
    let t = (f((e * dqx - g * dqy) as f32) / f(cross)) as f32;
    let u = (f((e * dpx - g * dpy) as f32) / f(cross)) as f32;
    if t < 0.0 || t > 1.0 || u < 0.0 || u > 1.0 {
        return None;
    }
    let t = f(t);
    Some(Vec2::new((f(p0.x) + dpx * t) as f32, (dpy * t + f(p0.y)) as f32))
}

/// What one call of the search's driver answers (`Pathfinding::Pathfinder::Step` 0x00A4E1B0).
#[derive(Clone, Debug, PartialEq)]
enum Slice {
    /// 4: the setup's call (the super A*, or the first level's plan), no path yet.
    Searching,
    /// 2, 3 or 7's leg: a leg or a smoothing pass made, the path as it stands walked while the later calls go on.
    Partial,
    /// 1: the path is done, the goal reached (`complete`) or the search given up part way; its passes settled.
    Done { complete: bool },
    /// 5 or 8: no route, or an end with no region.
    NoPath,
    /// 6: a leg's path ends on a cell of kind 7, a shut door's (the cell).
    Barred((i32, i32)),
}

/// The driver's state between its calls (the path record at MovementPath +0x14 and the search's output points): the setup's
/// routes, the call counter, the legs' place along the route and the smoothing's window. One call is one step
/// ([`Driver::step`]), as RequestPath makes one a call ([`WalkGrid::request`]).
#[derive(Clone, Debug)]
struct Driver {
    start: (i32, i32),
    goal: (i32, i32),
    /// The exact ends, which the path starts and (reached) ends with.
    ends: Option<(Vec2, Vec2)>,
    /// P+0x24: the calls so far, counted first thing on each (0x00A4E1C9).
    calls: usize,
    /// P+0: the setup's active byte, set by the first level's plan (0x00A4DD2F) or by one region for both ends (7,
    /// 0x00A4DA71); the super A* leaves it clear.
    active: bool,
    /// P+0x14: the second level's route, start first; empty where it was not searched.
    supers: Vec<(u32, u8)>,
    /// P+4: the first level's route, start first.
    nodes: Vec<(u32, u8)>,
    /// The cells walked, the start first.
    cells: Vec<(i32, i32)>,
    /// The output points and the smoothing's window.
    smoother: crate::ai::movement::walksmooth::Smoother,
    /// Whether the last leg has been made, and whether it reached the goal.
    done: Option<bool>,
    /// P+0x28: the cell the next leg starts from; P+0x2C: the index of the node it was last aimed at; P+0x48: the failed
    /// legs in a row.
    at: (i32, i32),
    index: usize,
    failed: u32,
}

impl Driver {
    fn new(start: (i32, i32), goal: (i32, i32), ends: Option<(Vec2, Vec2)>, m: Mover, smooth: bool) -> Self {
        Self {
            start,
            goal,
            ends,
            calls: 0,
            active: false,
            supers: Vec::new(),
            nodes: Vec::new(),
            cells: vec![start],
            smoother: crate::ai::movement::walksmooth::Smoother::new(m, smooth),
            done: None,
            at: start,
            index: 0,
            failed: 0,
        }
    }

    /// One call of the driver (0x00A4E1B0 and the leg 0x00A4D1F0), as the engine runs them (lib-agent-2's pf3 section 2):
    ///
    /// - The counter goes up first; a done path whose passes have settled answers 1 (`IsSmoothingDone` 0x00A4C4A0), a
    ///   done one not yet settled goes on like any other call and takes a pass, or answers 3 with none to make.
    /// - While the active byte is clear the setup runs ([`WalkGrid::super_setup`], [`WalkGrid::first_setup`], a call
    ///   each, 4), W.44 zeroed before it (0x00A4E287); both ends in one region of a block (or a grid with no coarse
    ///   level) is the fine search alone, whose leg runs in the same call (7).
    /// - Not ported, as the game cannot reach them: the inactive search's straight walk of the ends (0x00A4E21A,
    ///   `CanWalkStraight` with flags 0, 0, answering 1 with the two ends) is the walk RequestPath has failed on the
    ///   same ends in the same call before the driver runs (`MovementPath::Direct` 0x00A626F0 with 0, 0 at 0x0073ED92,
    ///   [`WalkGrid::request`]); and the second test of the active byte (0x00A4E27E) repeats the first, nothing between
    ///   them writing the byte.
    /// - On the [`REPLAN_CALL`]th call a long route's rest is planned ([`WalkGrid::replan`]), answering 4, 8 or 5.
    /// - Every pass answers 3 (`SmoothWindow` 0x00A4CE40, `CornerPass` 0x00A4D110, `CollapseTail` 0x00A4C5E0), and so does a
    ///   call of a done path with no pass to make.
    /// - A call after the setup is a leg only where the smoothing does not take it for a pass
    ///   ([`crate::ai::movement::walksmooth::Smoother::step`]).
    /// - A leg runs from where the last ended to the next route node's entrance cell, skipping a node on a cell of
    ///   kind 8 or more (0x00A4D1F0 steps the index on while the cell is over 7), and the last runs to the goal itself.
    /// - A leg that cannot reach its end ends at the node the fine search kept ([`WalkGrid::fine_search`]) and the
    ///   next leg starts from there; two legs in a row falling short end the whole search there, as found (the answer
    ///   1, "gave up part way": the count at the path's +0x48, its flag at +1). A last leg that falls short ends it
    ///   too. A leg that gets to its end resets the count. The leg after a failed one is searched with the cell
    ///   penalties off.
    /// - A leg whose path holds a cell of kind 7 is the answer 6, the barred cell the one nearest its end (see the
    ///   comment in the leg: 0x00A54EF0 keeps only that cell as the path and 0x00A4D1F0 answers 6 for it); it clears the
    ///   active byte.
    /// - **The corner commit** (0x00A4D4A5 to 0x00A4D4CB, 0x00A4C140, 0x00A4BAA0): a leg that reached its entrance with
    ///   another leg to follow past it commits only part of its path when the turn there is sharp (the squared
    ///   difference of the unit directions leg start to entrance, entrance to next entrance, 1.0 or more): the run of the
    ///   path's cells at its end that lie in the entrance's block, halved, and halved again if the angle at the entrance
    ///   is obtuse (run >> 2 over run >> 1, 0x00A4BAA0); the next leg starts at the cell where the commit stops, so it
    ///   rounds the corner. The three points are the leg's start and end and the next entrance's cell (0x00A4D1F0, which
    ///   calls 0x00A4C140 at 0x00A4D576 and 0x00A4BAA0 at 0x00A4D691).
    ///
    /// `follower` is the walker's next waypoint (the path's +0x88, `MovementPath::NextWaypoint` 0x00A625E0), which the call
    /// first takes into the smoothing's W.44 (`max`, 0x00A4E1B0's head); none for a search no walker follows, whose done
    /// path ends by [`crate::ai::movement::walksmooth::Smoother::is_settled_unfollowed`].
    fn step(&mut self, grid: &WalkGrid, m: Mover, follower: Option<usize>, far: bool) -> Slice {
        self.calls += 1;
        if let Some(next) = follower {
            self.smoother.follow(next);
        }
        // `IsSmoothingDone` (0x00A4C4A0): a done path whose passes have settled answers 1. One not yet settled goes on
        // through the calls below like any other, with the active byte still set (only a 6 or a 5 clears it).
        if let Some(complete) = self.done {
            let settled = match follower {
                Some(_) => self.smoother.is_smoothing_done(far),
                None => self.smoother.is_settled_unfollowed() || self.calls > 100_000,
            };
            if settled {
                return Slice::Done { complete };
            }
        }
        if !self.active {
            // W.44 is zeroed before Setup (0x00A4E287); the straight walk before it is not ported (the fn's doc).
            self.smoother.forget_follower();
            if grid.index(self.start.0, self.start.1).is_none() || grid.index(self.goal.0, self.goal.1).is_none() {
                return Slice::NoPath;
            }
            match grid.end_nodes(self.start, self.goal) {
                // No coarse level: the fine search alone. Not the exe's: Setup answers 5 for a grid with no map
                // abstraction (0x00A4D933). Paragon keeps such a grid as its own fixture, one fine search over the
                // whole grid (the flat-grid tests and the survey's comparison); a level's grid has its abstraction.
                None if grid.levels.is_empty() => self.setup(Vec::new()),
                None => return Slice::NoPath,
                // 7: one node for both ends, the route emptied (0x00A4DA66) and the leg in this call.
                Some((from, to)) if from == to => self.setup(Vec::new()),
                Some((from, to)) => {
                    if self.supers.is_empty()
                        && let Some(route) = grid.super_setup(from, to, self.start, self.goal, m)
                    {
                        return match route {
                            Some(route) => {
                                self.supers = route;
                                Slice::Searching
                            }
                            None => Slice::NoPath,
                        };
                    }
                    return match grid.first_setup(from, to, self.start, self.goal, &self.supers, m) {
                        Some(nodes) => {
                            self.setup(nodes);
                            Slice::Searching
                        }
                        None => Slice::NoPath,
                    };
                }
            }
        }
        if self.calls == REPLAN_CALL && self.supers.len() > SUPER_MIDPOINT_OVER {
            // `ReplanLongRoute` answers 4 (the move update walks nothing that update), or 8 or 5.
            return if grid.replan(&mut self.nodes, &self.supers, self.goal, m) {
                Slice::Searching
            } else {
                Slice::NoPath
            };
        }
        // The driver's choice between a leg and a pass over the points so far (0x00A4E2D6 on): `NeedsSmoothing`
        // (0x00A4C520) false is a leg; else the window, the corner and tail passes, and for a done path with no pass to
        // make the 3 (0x00A4E390), which `Smoother::step` answers false for, as it does for each pass.
        if !self.smoother.step(grid, self.calls, self.done.is_some(), far) {
            return Slice::Partial;
        }
        self.leg(grid, m, far)
    }

    /// What `Pathfinding::Pathfinder::Setup` (0x00A4D8E0) leaves for the legs once it has a route (the 4 at 0x00A4DD22)
    /// or one node for both ends (the 7 at 0x00A4DA5B): the first level's route, start first (empty for the 7), the
    /// route index at 0 (+0x2C), so the next leg starts from the walk's start (RunLeg 0x00A4D303 reads P+0x50 at index
    /// 0), and the active byte set. A re-setup with its super route kept (the call after a 6) so starts the legs over.
    ///
    /// Setup writes no +0x28: `at` is set here because the leg reads its start from it, where RunLeg reads the walk's
    /// start at index 0. The exact ends Setup stores (+0x50, +0x60, at 0x00A4DA77 and 0x00A4DD35) are the driver's own
    /// from [`Driver::new`], and the wide byte it copies into the first level's environment (0x00A4D950) is
    /// [`WalkGrid::first_setup`]'s `wide`. A grid with no map abstraction answers 5 in the exe (0x00A4D933); here it is
    /// Paragon's fixture for one fine search over the whole grid ([`Driver::step`]).
    fn setup(&mut self, nodes: Vec<(u32, u8)>) {
        self.nodes = nodes;
        self.index = 0;
        self.at = self.start;
        self.active = true;
    }

    /// A leg (0x00A4D1F0): see [`Driver::step`].
    fn leg(&mut self, grid: &WalkGrid, m: Mover, far: bool) -> Slice {
        let on_ground = |p: Vec2| p.extend(grid.ground(p));
        // The leg's end: the next node whose entrance cell is walkable, else the goal.
        let n = self.nodes.len();
        self.index += 1;
        let target = loop {
            if self.index + 1 >= n {
                self.index = n.saturating_sub(1);
                break self.goal;
            }
            let cell = grid.node_cell(self.nodes[self.index]);
            if grid.kind(cell.0, cell.1) > 7 {
                self.index += 1;
                continue;
            }
            break cell;
        };
        // The route's last node (RunLeg 0x00A4D1F0's `P+0x2C == count - 1`): a walk with no route nodes (both ends in one
        // region) has none, so its one leg is the goal's but its failure is not the last leg's end (0x00A4D7C8 counts it
        // a failed leg and returns 3 with the search still going).
        let routed = n > 0;
        let last = routed && self.index + 1 >= n;
        // An end off the grid (0x00A4D3C3 to 0x00A4D3ED) or an empty path (0x00A4D47E) clears the active byte and answers 5.
        let Some((path, reached)) = grid.fine_search(self.at, target, m, self.failed == 0) else {
            self.active = false;
            return Slice::NoPath;
        };
        let Some(&end) = path.last() else {
            self.active = false;
            return Slice::NoPath;
        };
        // The fine search ends by building its path (0x00A54EF0) from the goal or the kept node back to the start, and
        // then looks along it from that end for a cell the environment calls the barred kind (MapSearchEnvironment's
        // slot 3, 0x00A45570: kind 7): the first it finds replaces the whole path (the path is that one cell), which
        // 0x00A4D1F0 then sees is kind 7 and answers 6 with, clearing the active byte. So a shut door's cell anywhere on a
        // leg's path, the start's included, bars the walk, the cell the one nearest the leg's end.
        if let Some(&barred) = path.iter().rev().find(|&&(r, c)| grid.is_door_cell(r, c)) {
            self.active = false;
            return Slice::Barred(barred);
        }
        // The commit stops `cut` cells short of the leg's end where the corner is sharp (V[cut] of the engine's
        // goal-first path is the next leg's start; V[cut + 1] and on are committed).
        let mut cut = 0;
        // 0x00A4D4A5 to 0x00A4D4B0 and 0x00A4D58A: the route has an element after the leg's (P+0x2C + 1 < count), which
        // may be the goal's own node: a leg to the last entrance before the goal commits by the corner too; not with the
        // far-goal byte set.
        if reached && self.index + 1 < n && !far {
            cut = grid.corner_cut(&path, grid.node_cell(self.nodes[self.index + 1]));
        }
        // The first leg is the one that finds the path with no point (`Path::GetPointCount` 0, 0x00A4D75B to 0x00A4D762).
        let was_first = self.smoother.points.is_empty();
        // The cells AppendCellPath appends, each at `CellPosition` (0x00A49B70).
        let appended = append_cell_path(&path, cut, was_first);
        // P+0x28: the cell the commit stops at (0x00A4D758). With no route nodes the next leg starts from the walk's own
        // start again (0x00A4D2E0 reads P+0x50), not from where the failed one stopped.
        let stopped = path[path.len() - 1 - cut];
        self.at = if routed { stopped } else { self.start };
        // 0x00A4D80B to 0x00A4D866: a leg that reached its end, or the route's last, resets the count, and the last (or
        // the one leg of a walk with no route nodes) ends the search; one short of its end otherwise counts, and two in
        // a row give up (the flag at +1 set with the count over 1).
        let mut ending = None;
        if !reached && !last {
            self.failed += 1;
            if self.failed > 1 {
                ending = Some(false);
            }
        } else {
            self.failed = 0;
            if last || !routed {
                ending = Some(reached);
            }
        }
        // The cells walked, ending with the leg's end where the search ends (the goal's, or the kept node's it gave up at).
        self.cells.extend_from_slice(appended);
        if ending.is_some() {
            self.cells.push(end);
        }
        // The exact start leads the first leg's points (0x00A4D764, the path empty), the exact goal follows the last leg
        // once smoothed (0x00A4D86C, only where the leg reached it). An ending short of the goal adds no point: the path
        // ends with the last cell AppendCellPath appended, the end cell (V[0]) never among them.
        let mut new_points: Vec<Vec3> = Vec::new();
        if was_first {
            new_points.push(
                self.ends
                    .map_or_else(|| grid.centre(self.start.0, self.start.1), |e| on_ground(e.0)),
            );
        }
        new_points.extend(appended.iter().map(|&(r, c)| grid.cell_position(r, c)));
        let goal_point = match self.ends {
            Some(e) if ending == Some(true) => Some(on_ground(e.1)),
            // A search with no exact ends (the tests' cell searches): the goal cell's middle, smoothed with the leg.
            None if ending == Some(true) => {
                new_points.push(grid.centre(end.0, end.1));
                None
            }
            _ => None,
        };
        self.smoother.leg(grid, new_points, goal_point);
        self.done = ending;
        Slice::Partial
    }
}

/// The cells `Pathfinding::Pathfinder::AppendCellPath` (0x00A4C630) appends of a leg's fine path, here start first (the
/// exe's vector is goal first and read from its end, 0x00A4C69E): from the start on, stopping `cut` cells short of the
/// leg's end, so the cell the commit stops at (the next leg's start) and those after it are not appended (the
/// unsigned `i < size - 1 - cut`, 0x00A4C693). `first_leg` (RunLeg's 1 at 0x00A4D789, after it has added the exact start;
/// 0 at 0x00A4D7DB) skips the start cell; a later leg's start is the cell the last commit stopped at, not yet appended.
/// Each cell goes in at [`WalkGrid::cell_position`].
pub fn append_cell_path(path: &[(i32, i32)], cut: usize, first_leg: bool) -> &[(i32, i32)] {
    let committed = path.len().saturating_sub(1 + cut);
    let skip = usize::from(first_leg);
    if committed > skip { &path[skip..committed] } else { &[] }
}

/// A creature's path search between RequestPath's calls (`CCObject::RequestPath` 0x0073EA80, once an update from the move
/// update 0x007A9130): the path object's (`[creature+0xA40]`, a `MovementPath`) ends, kept while a search is under way
/// (0x0073D6E0), its found byte (+0x9D) and its driver's state ([`WalkGrid::request`]). It lives with the walker whose path
/// it makes, and goes with the walker's path when that is cleared (`MovementPath::Clear` 0x00A62F30, which every stop and
/// a fresh search's free reach).
#[derive(Clone, Debug)]
pub struct PathSearch {
    /// MovementPath +0x60 and +0x30: the ends settled by the call that found no search under way.
    start: Vec2,
    goal: Vec2,
    /// +0x9D: the answer 1 was given (`SetFound` 0x00A62810); every later call answers 1 at once (0x0073EAFD).
    found: bool,
    driver: Driver,
}

impl PathSearch {
    fn new(grid: &WalkGrid, start: Vec2, goal: Vec2, m: Mover, smooth: bool) -> Self {
        Self {
            start,
            goal,
            found: false,
            driver: Driver::new(grid.cell_of(start), grid.cell_of(goal), Some((start, goal)), m, smooth),
        }
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the driver's active byte set or its super route made; the ends are then
    /// kept.
    fn under_way(&self) -> bool {
        self.driver.active || !self.driver.supers.is_empty()
    }

    /// Whether the search has answered 1: every later call answers 1 and changes nothing.
    pub fn found(&self) -> bool {
        self.found
    }
}

/// What a RequestPath call answers ([`WalkGrid::request`]), and what the move update does with it (0x007A9130).
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// 4: still searching. The move update returns 0 with nothing walked or counted, and asks again on the next update.
    Searching,
    /// 1 (`done`) or 2, 3 and 7: the path as this call leaves it, the start first (one point: already there). The move
    /// update walks it; while it is not done the search is asked again each update and the path grows.
    Path { points: Vec<Vec3>, done: bool },
    /// 1 at the head (0x0073EAFD): found by an earlier call; the path given then stands.
    Found,
    /// 5 or 8: no path.
    NoPath,
    /// 6: a shut door's cell (its middle) ends a leg; no path.
    Barred(Vec2),
}

/// A RequestPath call's answer, and where the creature is to be put before it walks: a start that was not free moved by
/// NearestFree (SetPosition 0x00695540, on the call that settles the ends).
#[derive(Clone, Debug)]
pub struct Request {
    pub answer: Answer,
    pub moved_start: Option<Vec2>,
}

/// The coarse level's plan for a walk (0x00A4D8E0's first two calls, [`WalkGrid::plan`]), for the tests.
#[cfg(test)]
enum Planned {
    /// No region for an end (the answer 8) or no route (5).
    Nowhere,
    /// Both ends in one region of one block (7, the fine search alone).
    Same,
    Route(Plan),
}

/// A first-level route and the second-level route it was planned over.
#[cfg(test)]
struct Plan {
    /// The first level's route, start first (to the entrance under the super route's middle node if that is 26 nodes
    /// or more): a node is a block and its region.
    nodes: Vec<(u32, u8)>,
    /// The second-level route, start first; empty where the second level was not searched.
    supers: Vec<(u32, u8)>,
}

/// What the coarse level says of a walk as cells, for the tests: no region or no route, one region, the route's cells,
/// or a long second-level route's plan to its middle.
#[cfg(test)]
#[derive(Debug)]
pub(crate) enum Coarse {
    Nowhere,
    Same,
    Route(Vec<(i32, i32)>),
    /// A long second-level route planned to its middle only: the cells to the entrance under that node.
    Midway(Vec<(i32, i32)>),
}

/// Whether the turn at `p2` is sharp, that is, IsGentleTurn (0x00A4C140) returns 0 (the caller, 0x00A4D57D, then cuts the
/// corner): the squared difference of the two unit rays out of `p2`, to `p1` and to `p3`, is 1.0 or more (the float at
/// 0x00ADDC94, or unordered), the angle between the rays 60 degrees or more. Cells are (row, column); the exe's
/// first argument of each point is its column.
fn corner_is_sharp(p1: (i32, i32), p2: (i32, i32), p3: (i32, i32)) -> bool {
    let ray = |to: (i32, i32)| Vec2::normalized(Vec2::new((to.1 - p2.1) as f32, (to.0 - p2.0) as f32));
    // A NaN is not gentle either (the exe's TEST AH,5 at 0x00A4C286).
    let squared = (ray(p1) - ray(p3)).length_squared();
    squared >= 1.0 || squared.is_nan()
}

/// The generic A* (0x00A53440, shared by the first level's environment and the second's): from a node to the goal
/// over `edges`, a step costing `step`, the estimate weighed by [`ESTIMATE_WEIGHT`].
/// The route's nodes, the start first (the engine's output is goal-first and its callers reverse it); the popped goal
/// ends it. The records are the engine's (0x00A52470): a node unseen is pushed, an open one relaxed only by a lower g,
/// a closed one skipped (no reopening). The start's f is its estimate unweighted. The order of the open list is
/// [`EngineHeap`]'s. The stopwatch is asked after each neighbour ([`Mover::budget`]): out, there is no route.
fn coarse_astar(
    from: (u32, u8),
    to: (u32, u8),
    edges: impl Fn((u32, u8)) -> Vec<(u32, u8)>,
    step: impl Fn((u32, u8), (u32, u8)) -> f32,
    estimate: impl Fn((u32, u8)) -> f32,
    budget: Option<f32>,
    clock: &Clock,
) -> Option<Vec<(u32, u8)>> {
    // The call's stopwatch (0x00A53440): out of time, the level has no route (5).
    let watch = Stopwatch::start(clock, budget);
    // Records by node: a dense key for the heap.
    let mut keys: HashMap<(u32, u8), usize> = HashMap::new();
    let mut nodes: Vec<(u32, u8)> = vec![from];
    let mut cost: Vec<f32> = vec![0.0];
    let mut parent: Vec<Option<usize>> = vec![None];
    keys.insert(from, 0);
    let mut open = EngineHeap::with_keys(0);
    open.push(HeapItem {
        f: estimate(from),
        g: 0.0,
        key: 0,
    });
    while let Some(top) = open.pop() {
        let node = nodes[top.key];
        if node == to {
            let mut route = vec![node];
            let mut at = top.key;
            while let Some(prev) = parent[at] {
                route.push(nodes[prev]);
                at = prev;
            }
            route.reverse();
            return Some(route);
        }
        let g = cost[top.key];
        for next in edges(node) {
            let g_next = g + step(node, next);
            let key = *keys.entry(next).or_insert_with(|| {
                nodes.push(next);
                cost.push(f32::INFINITY);
                parent.push(None);
                nodes.len() - 1
            });
            match open.state(key) {
                HeapState::Closed => {}
                // `AbstractSearch::RelaxOpenNode` (0x00A533C0): f lowered by the g saved, the parent noted.
                HeapState::Open => {
                    if open.relax_open_node(key, g_next) {
                        cost[key] = g_next;
                        parent[key] = Some(top.key);
                    }
                }
                HeapState::Unseen => {
                    cost[key] = g_next;
                    parent[key] = Some(top.key);
                    // `AbstractSearch::PushOpenNode` (0x00A53340): g is the parent's g plus the step's cost, stored as a
                    // float (0x00A5337A); f is the cost from the node to the goal (the same environment call, the goal's,
                    // 0x00A53392) times the weight plus that g, rounded to the float once as it is stored (0x00A5339F); the
                    // parent is noted (0x00A533A4) and the node pushed (`AStarSearch::HeapPush` 0x00A53200).
                    open.push(HeapItem {
                        f: (f64::from(g_next) + ESTIMATE_WEIGHT * f64::from(estimate(next))) as f32,
                        g: g_next,
                        key,
                    });
                }
            }
            // After each neighbour, the stopwatch.
            if watch.out(clock) {
                return None;
            }
        }
    }
    None
}

/// A search's outcome ([`WalkGrid::search_route`]).
#[derive(Debug)]
#[cfg(test)]
pub struct Found {
    /// The cells walked, the start first; the last is the goal's where `complete`, else where the search gave up.
    pub cells: Vec<(i32, i32)>,
    /// Whether the goal was reached.
    pub complete: bool,
    /// The answer 6: the kind 7 cell (a shut door's) nearest the end of a stretch's path, no path then.
    pub barred: Option<(i32, i32)>,
    /// The driver's calls (0x00A4E1B0's counter, +0x24) up to the answer: for the answer 6 the call of the leg that
    /// gave it (0x00A4D1F0, one leg a call), the setup's calls before it (the super A* the first where there is one,
    /// the first level's plan the next; none where both ends are in one node, the answer 7's legs starting at once).
    pub calls: usize,
    /// The driver's call on which the first leg ran (0 where none did): the first answer that is not 4, a path's
    /// first walk (the leg's 3, 0x00A4D1F0) or the 6 of a door on the first leg.
    pub first_leg: usize,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// FanSearch (0x0073DF70) on open ground: every ray passes, so only the grid and the jitter choose. The engine always
    /// casts its rays ([`WalkGrid::fan_search_with`]); this is the tests' fixture for the search alone.
    fn fan_search(g: &WalkGrid, start: Vec2, dir: Vec2, reach: f32, m: Mover, rng: &mut Randoms) -> Option<Vec2> {
        g.fan_search_with(start, dir, reach, m, rng, &|_| true, &|_| true)
    }

    impl WalkGrid {
        /// For the smoothing's and the stamps' tests.
        pub(crate) fn test_grid(bytes: Vec<u8>, side: i32) -> WalkGrid {
            make(bytes, side)
        }
    }

    /// Fixture: the test grids' padding, half their 0.5 m cell.
    const TEST_PADDING: f32 = 0.25;
    /// Fixture: the cells on a side of the step tests' grid.
    const STEP_SIDE: i32 = 10;
    /// Fixture: a cell inside it.
    const FROM_CELL: (i32, i32) = (5, 5);
    /// Fixture: the cell east of [`FROM_CELL`].
    const EAST_CELL: (i32, i32) = (5, 6);
    /// Fixture: an x that is cell 1 at the test padding and cell 0 at [`WIDE_PADDING`].
    const EDGE_X: f32 = 0.6;
    /// Fixture: a padding of a whole cell.
    const WIDE_PADDING: f32 = 0.5;

    fn make(bytes: Vec<u8>, side: i32) -> WalkGrid {
        let count = (side * side) as usize;
        WalkGrid {
            columns: side,
            rows: side,
            cell: 0.5,
            padding: TEST_PADDING,
            base: Vec2::ZERO,
            base_z: 0.0,
            bytes,
            sounds: Arc::new(Vec::new()),
            light_subsets: Arc::new(Vec::new()),
            heights: Arc::new(vec![0; count]),
            height_unit: 0.0,
            clearance: 0.0,
            levels: Arc::new(Vec::new()),
            stampers: HashMap::new(),
            placeables: HashMap::new(),
            trap_detected: Default::default(),
            areas_of_effect: HashMap::new(),
            creatures: stamps::Creatures::default(),
            clock: Clock::default(),
        }
    }

    /// A grid of `rows` by `columns` whose cell i holds byte i, for `CellKind`'s (0x00A49070) tests.
    fn counted(rows: i32, columns: i32) -> WalkGrid {
        let mut g = make((0..(rows * columns) as u8).collect(), rows);
        g.rows = rows;
        g.columns = columns;
        g
    }

    /// `CellKind` (0x00A49070): the kind is the byte's low four bits; the counters and the ring above never show.
    #[test]
    fn cell_kind_0x00a49070_answers_the_low_four_bits() {
        let g = make(vec![0xF3, 0x10, 0x27, 0xC8], 2);
        assert_eq!([g.kind(0, 0), g.kind(0, 1), g.kind(1, 0), g.kind(1, 1)], [3, 0, 7, 8]);
    }

    /// `CellKind` (0x00A49070): cell (row, column) is byte row * columns + column, the columns the stride.
    #[test]
    fn cell_kind_0x00a49070_reads_row_major_by_the_columns() {
        let g = counted(2, 3);
        assert_eq!([g.kind(0, 2), g.kind(1, 0), g.kind(1, 2)], [2, 3, 5]);
        let g = counted(3, 2);
        assert_eq!([g.kind(0, 1), g.kind(1, 0), g.kind(2, 1)], [1, 2, 5]);
    }

    /// `CellKind` (0x00A49070): a row below 0 is off the grid.
    #[test]
    fn cell_kind_0x00a49070_row_below_zero_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(-1, 1), OFF_GRID);
        assert_eq!(g.kind(0, 1), 1);
    }

    /// `CellKind` (0x00A49070): a column below 0 is off the grid, not the last cell of the row before.
    #[test]
    fn cell_kind_0x00a49070_column_below_zero_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(1, -1), OFF_GRID);
        assert_eq!(g.kind(1, 0), 4);
    }

    /// `CellKind` (0x00A49070): a row at the row count or past it is off the grid; the last row reads its byte.
    #[test]
    fn cell_kind_0x00a49070_row_at_count_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(2, 2), 10);
        assert_eq!([g.kind(3, 0), g.kind(4, 0)], [OFF_GRID, OFF_GRID]);
    }

    /// `CellKind` (0x00A49070): a column at the column count or past it is off the grid, not the next row's first cell;
    /// the last column reads its byte.
    #[test]
    fn cell_kind_0x00a49070_column_at_count_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(0, 3), 3);
        assert_eq!([g.kind(0, 4), g.kind(0, 5)], [OFF_GRID, OFF_GRID]);
    }

    /// `CellKind` (0x00A49070): a grid holding no cells answers off the grid for a cell inside its rows and columns.
    #[test]
    fn cell_kind_0x00a49070_no_cells_is_off_grid() {
        let g = make(Vec::new(), 3);
        assert_eq!([g.kind(0, 0), g.kind(1, 2)], [OFF_GRID, OFF_GRID]);
    }

    /// A grid of `rows` by `columns` with every byte the one given, for `AddPlaceableCounter`'s (0x00A490B0) tests.
    fn filled(rows: i32, columns: i32, byte: u8) -> WalkGrid {
        let mut g = make(vec![byte; (rows * columns) as usize], rows);
        g.rows = rows;
        g.columns = columns;
        g
    }

    /// `AddPlaceableCounter` (0x00A490B0): a cell's counter, bits 4-5, goes up by one a call.
    #[test]
    fn add_placeable_counter_0x00a490b0_adds_one() {
        let mut g = filled(3, 3, 0);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x10);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x20);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x30);
    }

    /// `AddPlaceableCounter` (0x00A490B0): a counter at 3 stays at 3, neither wrapping to 0 nor carrying into the ring.
    #[test]
    fn add_placeable_counter_0x00a490b0_stops_at_three() {
        let mut g = filled(3, 3, 0x30);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x30);
        let mut g = filled(3, 3, 0xB5);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0xB5);
    }

    /// `AddPlaceableCounter` (0x00A490B0): only bits 4-5 are written; the kind (bits 0-3) and the ring (6-7) are kept.
    #[test]
    fn add_placeable_counter_0x00a490b0_keeps_the_kind_and_ring() {
        let mut g = filled(3, 3, 0xC7);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0xD7);
        assert_eq!(g.kind(1, 1), 7);
        let mut g = filled(3, 3, 0x4F);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x5F);
    }

    /// `AddPlaceableCounter` (0x00A490B0): cell (row, column) is byte row * columns + column; on a grid that is not
    /// square, that cell alone is counted.
    #[test]
    fn add_placeable_counter_0x00a490b0_counts_row_major_by_the_columns() {
        let mut g = filled(2, 3, 0);
        g.add_counter(1, 0);
        assert_eq!(g.bytes, vec![0, 0, 0, 0x10, 0, 0]);
        let mut g = filled(3, 2, 0);
        g.add_counter(1, 0);
        assert_eq!(g.bytes, vec![0, 0, 0x10, 0, 0, 0]);
    }

    /// `AddPlaceableCounter` (0x00A490B0): a cell off the grid changes nothing, not the row before's last cell nor the
    /// next row's first.
    #[test]
    fn add_placeable_counter_0x00a490b0_off_grid_changes_nothing() {
        let mut g = filled(3, 4, 0);
        let before = g.clone();
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            g.add_counter(r, c);
        }
        assert!(g.same_bytes(&before));
        g.add_counter(2, 3);
        assert_eq!(g.bytes[11], 0x10, "the last row's last column is on the grid");
    }

    /// `AddPlaceableCounter` (0x00A490B0): a grid holding no cells changes nothing, even inside its rows and columns.
    #[test]
    fn add_placeable_counter_0x00a490b0_no_cells_changes_nothing() {
        let mut g = make(Vec::new(), 3);
        g.add_counter(1, 1);
        assert!(g.bytes.is_empty());
        assert_eq!(g.kind(1, 1), OFF_GRID);
    }

    /// `RemovePlaceableCounter` (0x00A49110): a cell's counter, bits 4-5, goes down by one a call.
    #[test]
    fn remove_placeable_counter_0x00a49110_takes_one_off() {
        let mut g = filled(3, 3, 0x30);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0x20);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0x10);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0);
    }

    /// `RemovePlaceableCounter` (0x00A49110): a counter at 0 stays at 0, neither wrapping to 3 nor borrowing from the ring.
    #[test]
    fn remove_placeable_counter_0x00a49110_stops_at_zero() {
        let mut g = filled(3, 3, 0);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0);
        let mut g = filled(3, 3, 0xC5);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0xC5);
    }

    /// `RemovePlaceableCounter` (0x00A49110): only bits 4-5 are written; the kind (bits 0-3) and the ring (6-7) are kept.
    #[test]
    fn remove_placeable_counter_0x00a49110_keeps_the_kind_and_ring() {
        let mut g = filled(3, 3, 0xF7);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0xE7);
        assert_eq!(g.kind(1, 1), 7);
        let mut g = filled(3, 3, 0x5F);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0x4F);
    }

    /// `RemovePlaceableCounter` (0x00A49110): cell (row, column) is byte row * columns + column; on a grid that is not
    /// square, that cell alone is taken off.
    #[test]
    fn remove_placeable_counter_0x00a49110_takes_off_row_major_by_the_columns() {
        let mut g = filled(2, 3, 0x10);
        g.remove_counter(1, 0);
        assert_eq!(g.bytes, vec![0x10, 0x10, 0x10, 0, 0x10, 0x10]);
        let mut g = filled(3, 2, 0x10);
        g.remove_counter(1, 0);
        assert_eq!(g.bytes, vec![0x10, 0x10, 0, 0x10, 0x10, 0x10]);
    }

    /// `RemovePlaceableCounter` (0x00A49110): a cell off the grid changes nothing, not the row before's last cell nor
    /// the next row's first.
    #[test]
    fn remove_placeable_counter_0x00a49110_off_grid_changes_nothing() {
        let mut g = filled(3, 4, 0x10);
        let before = g.clone();
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            g.remove_counter(r, c);
        }
        assert!(g.same_bytes(&before));
        g.remove_counter(2, 3);
        assert_eq!(g.bytes[11], 0, "the last row's last column is on the grid");
    }

    /// `RemovePlaceableCounter` (0x00A49110): a grid holding no cells changes nothing, even inside its rows and columns.
    #[test]
    fn remove_placeable_counter_0x00a49110_no_cells_changes_nothing() {
        let mut g = make(Vec::new(), 3);
        g.remove_counter(1, 1);
        assert!(g.bytes.is_empty());
        assert_eq!(g.kind(1, 1), OFF_GRID);
    }

    /// `CellCounter` (0x00A49160): a cell's counter is its byte's bits 4-5; the kind and the ring never show.
    #[test]
    fn cell_counter_0x00a49160_answers_bits_four_and_five() {
        let g = make(vec![0xCF, 0x1F, 0xE7, 0x30], 2);
        assert_eq!(
            [
                g.placeable_counter(0, 0),
                g.placeable_counter(0, 1),
                g.placeable_counter(1, 0),
                g.placeable_counter(1, 1)
            ],
            [0, 1, 2, 3]
        );
    }

    /// `CellCounter` (0x00A49160): cell (row, column) is byte row * columns + column, the columns the stride.
    #[test]
    fn cell_counter_0x00a49160_reads_row_major_by_the_columns() {
        let bytes = vec![0x00, 0x10, 0x20, 0x30, 0x00, 0x10];
        let mut g = filled(2, 3, 0);
        g.bytes = bytes.clone();
        assert_eq!(
            [
                g.placeable_counter(0, 2),
                g.placeable_counter(1, 0),
                g.placeable_counter(1, 2)
            ],
            [2, 3, 1]
        );
        let mut g = filled(3, 2, 0);
        g.bytes = bytes;
        assert_eq!(
            [
                g.placeable_counter(0, 1),
                g.placeable_counter(1, 0),
                g.placeable_counter(2, 1)
            ],
            [1, 2, 1]
        );
    }

    /// `CellCounter` (0x00A49160): a cell off the grid answers 0, not the row before's last cell nor the next row's
    /// first; the last row and column read their byte.
    #[test]
    fn cell_counter_0x00a49160_off_grid_is_zero() {
        let g = filled(3, 4, 0x20);
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            assert_eq!(g.placeable_counter(r, c), 0, "({r}, {c})");
        }
        assert_eq!([g.placeable_counter(2, 3), g.placeable_counter(0, 0)], [2, 2]);
    }

    /// `CellCounter` (0x00A49160): a grid holding no cells answers 0, even inside its rows and columns.
    #[test]
    fn cell_counter_0x00a49160_no_cells_is_zero() {
        let g = make(Vec::new(), 3);
        assert_eq!([g.placeable_counter(0, 0), g.placeable_counter(1, 2)], [0, 0]);
    }

    /// `CellRingCounter` (0x00A49240): a ring counter of 0 answers 0, one of 1 answers 1.
    #[test]
    fn cell_ring_counter_0x00a49240_zero_and_one_answer_themselves() {
        let g = make(vec![0x00, 0x40, 0x00, 0x40], 2);
        assert_eq!([g.crowd_counter(0, 0), g.crowd_counter(0, 1)], [0, 1]);
    }

    /// `CellRingCounter` (0x00A49240): a ring counter of 2 or 3 answers 1, not the count; the debugging read still shows it.
    #[test]
    fn cell_ring_counter_0x00a49240_two_and_three_answer_one() {
        let g = make(vec![0x80, 0xC0, 0x00, 0x00], 2);
        assert_eq!([g.crowd_counter(0, 0), g.crowd_counter(0, 1)], [1, 1]);
        assert_eq!([g.ring_of(0, 0), g.ring_of(0, 1)], [2, 3]);
    }

    /// `CellRingCounter` (0x00A49240): the kind and the placeable counter (the low six bits) never change the answer.
    #[test]
    fn cell_ring_counter_0x00a49240_ignores_the_low_six_bits() {
        let g = make(vec![0x3F, 0x37, 0x7F, 0xBF], 2);
        assert_eq!(
            [
                g.crowd_counter(0, 0),
                g.crowd_counter(0, 1),
                g.crowd_counter(1, 0),
                g.crowd_counter(1, 1)
            ],
            [0, 0, 1, 1]
        );
    }

    /// `CellRingCounter` (0x00A49240): cell (row, column) is byte row * columns + column, the columns the stride.
    #[test]
    fn cell_ring_counter_0x00a49240_reads_row_major_by_the_columns() {
        let bytes = vec![0, 0, 0x40, 0, 0, 0];
        let mut g = filled(2, 3, 0);
        g.bytes = bytes.clone();
        assert_eq!([g.crowd_counter(0, 2), g.crowd_counter(1, 0)], [1, 0]);
        let mut g = filled(3, 2, 0);
        g.bytes = bytes;
        assert_eq!([g.crowd_counter(0, 2), g.crowd_counter(1, 0)], [0, 1]);
    }

    /// `CellRingCounter` (0x00A49240): a cell off the grid answers 0, not the row before's last cell nor the next row's
    /// first; the last row and column read their byte.
    #[test]
    fn cell_ring_counter_0x00a49240_off_grid_is_zero() {
        let g = filled(3, 4, 0xC0);
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            assert_eq!(g.crowd_counter(r, c), 0, "({r}, {c})");
        }
        assert_eq!([g.crowd_counter(2, 3), g.crowd_counter(0, 0)], [1, 1]);
    }

    /// `CellRingCounter` (0x00A49240): a grid holding no cells answers 0, even inside its rows and columns.
    #[test]
    fn cell_ring_counter_0x00a49240_no_cells_is_zero() {
        let g = make(Vec::new(), 3);
        assert_eq!([g.crowd_counter(0, 0), g.crowd_counter(1, 2)], [0, 0]);
    }

    /// `GetLightSubset` (0x00A49010): 255 is none in the 16-bit list as in the 8-bit one; any other entry, 0xFFFF
    /// included, is the subset's index.
    #[test]
    fn get_light_subset_0x00a49010_255_is_none_in_either_list() {
        let mut g = make(vec![0u8; 4], 2);
        g.light_subsets = Arc::new(vec![NO_LIGHT_SUBSET, 300, 0xFFFF, 0]);
        // Cell size 0.5 from the origin: (row 0, column 0), (0, 1), (1, 0), (1, 1).
        assert_eq!(g.light_subset(Vec2::new(0.25, 0.25)), None);
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.25)), Some(300));
        assert_eq!(g.light_subset(Vec2::new(0.25, 0.75)), Some(0xFFFF));
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.75)), Some(0));
    }

    /// `CellSoundData` returns the cell's raw byte: a -1 cell is 0xFF, surface 15, not silence.
    #[test]
    fn a_cells_sound_byte_is_raw() {
        let mut g = make(vec![0u8; 4], 2);
        g.sounds = Arc::new(vec![0x35, -1, 0x02, 0]);
        // Cell size 0.5 from the origin: cell (row 0, column 0) and (0, 1), then (1, 0).
        assert_eq!(g.sound_byte(Vec2::new(0.25, 0.25)), 0x35);
        let edge = g.sound_byte(Vec2::new(0.75, 0.25));
        assert_eq!((edge, edge & 0xF), (0xFF, 15));
        assert_eq!(g.sound_byte(Vec2::new(0.25, 0.75)), 0x02);
        // Off the grid, and with no sounds: 0.
        assert_eq!(g.sound_byte(Vec2::new(5.0, 5.0)), 0);
        g.sounds = Arc::new(Vec::new());
        assert_eq!(g.sound_byte(Vec2::new(0.25, 0.25)), 0);
    }

    /// `GetCellData` (0x00A46870) reads the cell `RowOfPoint` and `ColumnOfPoint` give, the grid's padding taken off and
    /// 0.5 added: at a padding of a whole cell, x = 0.6 is column 0 (trunc((0.6 - 0.5) / 0.5 + 0.5) = 0), not the
    /// column 1 a floor of x over the cell gives; at the test padding it is column 1.
    #[test]
    fn get_cell_data_0x00a46870_reads_the_cell_by_row_and_column_of_point() {
        let mut g = make(vec![0u8; 4], 2);
        g.sounds = Arc::new(vec![0x11, 0x22, 0x33, 0x44]);
        g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
        let p = Vec2::new(EDGE_X, 0.1);
        assert_eq!(g.sound_byte(p), 0x22);
        assert_eq!(g.light_subset(p), Some(2));
        g.padding = WIDE_PADDING;
        assert_eq!(g.sound_byte(p), 0x11);
        assert_eq!(g.light_subset(p), Some(1));
    }

    /// `GetCellData` (0x00A46870): a point below the grid's base reads the first row and column (`RowOfPoint` 0x00A4942F
    /// takes a negative index as 0), for the sound byte and the light subset alike.
    #[test]
    fn get_cell_data_0x00a46870_below_the_base_reads_the_first_cells() {
        let mut g = make(vec![0u8; 4], 2);
        g.sounds = Arc::new(vec![0x11, 0x22, 0x33, 0x44]);
        g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
        assert_eq!(g.sound_byte(Vec2::new(-3.0, -3.0)), 0x11);
        assert_eq!(g.light_subset(Vec2::new(-3.0, -3.0)), Some(1));
        assert_eq!(g.sound_byte(Vec2::new(0.75, -3.0)), 0x22);
        assert_eq!(g.light_subset(Vec2::new(-3.0, 0.75)), Some(3));
    }

    /// `GetCellData` (0x00A46870): a grid of no columns or rows has no cell (0x00A4688B, 0x00A46891), so the sound reads the
    /// caller's 0 and the light subset none.
    #[test]
    fn get_cell_data_0x00a46870_a_grid_without_cells_has_none() {
        let g = make(Vec::new(), 0);
        assert_eq!(g.sound_byte(Vec2::new(-1.0, -1.0)), 0);
        assert_eq!(g.light_subset(Vec2::new(-1.0, -1.0)), None);
        assert_eq!(g.sound_byte(Vec2::ZERO), 0);
        assert_eq!(g.light_subset(Vec2::ZERO), None);
    }

    /// `GetCellData` (0x00A46870) hands on what `GetLightSubset` (0x00A49010) answers: no subset for a cell past the grid's
    /// far edge (0x00A49029, 0x00A49030) and for a grid with no subset list (0x00A4905B), the cell's index otherwise.
    #[test]
    fn get_cell_data_0x00a46870_light_subset_is_none_past_the_far_edge_or_without_a_list() {
        let mut g = make(vec![0u8; 4], 2);
        g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.75)), Some(4));
        assert_eq!(g.light_subset(Vec2::new(5.0, 0.25)), None);
        assert_eq!(g.light_subset(Vec2::new(0.25, 5.0)), None);
        g.light_subsets = Arc::new(Vec::new());
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.75)), None);
    }

    /// `GetCellHeight` (0x00A473A0): a point below the grid's base reads its first row and column (`RowOfPoint` 0x00A4942F
    /// takes a negative cell as 0); one past its far edge, or a grid with no heights, reads 0 (`CellHeight` 0x00A492E6,
    /// 0x00A492DD).
    #[test]
    fn a_cell_height_below_the_base_is_the_first_cells() {
        let mut g = make(vec![0u8; 4], 2);
        g.heights = Arc::new(vec![4, 0, 0, 0]);
        g.height_unit = 0.5;
        assert_eq!(g.cell_height(Vec2::new(0.25, 0.25)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(-3.0, -3.0)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(5.0, 0.25)), 0.0);
        g.heights = Arc::new(Vec::new());
        assert_eq!(g.cell_height(Vec2::new(0.25, 0.25)), 0.0);
    }

    /// A grid of `rows` by `columns` whose cell i has stored height `heights[i]`, a stored unit being 0.0625 m (the
    /// double `CellHeight` multiplies by, 0x00B4A148).
    fn heighted(rows: i32, columns: i32, heights: Vec<i16>) -> WalkGrid {
        let mut g = make(vec![0u8; (rows * columns) as usize], rows);
        g.rows = rows;
        g.columns = columns;
        g.heights = Arc::new(heights);
        g.height_unit = 0.0625;
        g
    }

    /// `CellHeight` (0x00A492D0): a grid with no heights (+0x40 null) answers 0 even for a cell inside it (0x00A492DD).
    #[test]
    fn cell_height_0x00a492d0_a_grid_without_heights_answers_0() {
        let g = heighted(2, 2, Vec::new());
        assert_eq!(g.height(0, 0), 0.0);
        assert_eq!(g.height(1, 1), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a row at or past the rows, or a column at or past the columns, answers 0 (0x00A492E6,
    /// 0x00A492F1), though the heights list is long enough to hold an entry at row * columns + column.
    #[test]
    fn cell_height_0x00a492d0_past_the_far_edge_answers_0() {
        let g = heighted(2, 3, vec![16; 12]);
        assert_eq!(g.height(1, 2), 1.0, "the last cell is on the grid");
        assert_eq!(g.height(2, 0), 0.0);
        assert_eq!(g.height(3, 0), 0.0);
        assert_eq!(g.height(0, 3), 0.0, "column 3 would be cell (1, 0) row by row");
        assert_eq!(g.height(0, 4), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a negative row or column answers 0 (0x00A492F5, 0x00A492F9), not a cell before it.
    #[test]
    fn cell_height_0x00a492d0_a_negative_row_or_column_answers_0() {
        let g = heighted(2, 3, vec![16; 6]);
        assert_eq!(g.height(-1, 0), 0.0);
        assert_eq!(g.height(0, -1), 0.0);
        assert_eq!(
            g.height(1, -1),
            0.0,
            "column -1 of row 1 would be cell (0, 2) row by row"
        );
        assert_eq!(g.height(-1, -1), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a cell's height is its stored value, signed (MOVSX 0x00A49300), times 0.0625 m (0x00B4A148).
    #[test]
    fn cell_height_0x00a492d0_is_the_signed_stored_height_in_sixteenths() {
        let g = heighted(1, 4, vec![16, -8, i16::MAX, i16::MIN]);
        assert_eq!(g.height(0, 0), 1.0);
        assert_eq!(g.height(0, 1), -0.5);
        assert_eq!(g.height(0, 2), 2047.9375);
        assert_eq!(g.height(0, 3), -2048.0);
    }

    /// `CellHeight` (0x00A492D0): cell (row, column) is entry row * columns + column, the columns the stride
    /// (0x00A492FB-0x00A49300).
    #[test]
    fn cell_height_0x00a492d0_reads_row_by_row() {
        let g = heighted(2, 3, vec![1, 2, 3, 4, 5, 6]);
        let read: Vec<f32> = (0..2)
            .flat_map(|r| (0..3).map(move |c| (r, c)))
            .map(|(r, c)| g.height(r, c))
            .collect();
        assert_eq!(read, [0.0625, 0.125, 0.1875, 0.25, 0.3125, 0.375]);
    }

    /// A grid as the host hands it over ([`WalkGrid::new`]): 2 rows by 3 columns of half-metre cells, its base point
    /// (100, 10, 5), its padding an eighth of a metre, heights in sixteenths of a metre, for `CellPosition`'s tests.
    fn placed(heights: Vec<i16>) -> WalkGrid {
        WalkGrid::new(Grid {
            columns: 3,
            rows: 2,
            cell_size: 0.5,
            base: Vec2::new(100.0, 10.0),
            base_z: 5.0,
            cells: vec![0; 6],
            heights,
            height_unit: 0.0625,
            padding: 0.125,
            ..Grid::default()
        })
    }

    /// [`placed`] with cell (row, column) at stored height (row * 3 + column + 1) * 16: r * 3 + c + 1 metres.
    fn placed_counted() -> WalkGrid {
        placed((1..=6).map(|i| i * 16).collect())
    }

    /// `GetCellHeight` (0x00A473A0): a grid of no rows (+0x20 <= 0) or no columns (+0x24 <= 0) answers 0 (0x00A473BB,
    /// 0x00A473C1), wherever the point.
    #[test]
    fn get_cell_height_0x00a473a0_a_grid_of_no_rows_or_columns_answers_0() {
        for (rows, columns) in [(0, 2), (2, 0), (0, 0)] {
            let g = heighted(rows, columns, vec![16; 4]);
            for p in [Vec2::new(0.25, 0.25), Vec2::new(-1.0, -1.0), Vec2::new(0.75, 0.25)] {
                assert_eq!(g.cell_height(p), 0.0, "{rows} by {columns} at {p:?}");
            }
        }
    }

    /// `GetCellHeight` (0x00A473A0): the row from y (`RowOfPoint` 0x00A49410, CALL 0x00A473CC), the column from x
    /// (`ColumnOfPoint` 0x00A49440, CALL 0x00A473D6), the cell's stored height times the unit (`CellHeight` 0x00A492D0); and
    /// `GetGridHeightAt` (0x0073DE20) answers the same.
    #[test]
    fn get_cell_height_0x00a473a0_reads_the_cell_by_row_from_y_and_column_from_x() {
        let g = placed_counted();
        for (p, want) in [
            (Vec2::new(100.0, 10.0), 1.0),
            (Vec2::new(100.9, 10.0), 3.0),
            (Vec2::new(100.0, 10.4), 4.0),
            (Vec2::new(100.9, 10.4), 6.0),
        ] {
            assert_eq!(g.cell_height(p), want, "{p:?}");
            assert_eq!(g.grid_height_at(p), want, "{p:?}");
        }
    }

    /// `RowOfPoint` and `ColumnOfPoint` (0x00A49410, 0x00A49440) round: trunc((v - padding - base) / cell + 0.5). With a
    /// base of 100 and a padding of 0.125, column 1 starts at 100.375, not 100.5: 100.4 and 100.375 read column 1, 100.37
    /// column 0; a point below the base reads the first row and column, not 0.
    #[test]
    fn get_cell_height_0x00a473a0_finds_the_cell_by_the_rounded_index() {
        let g = placed_counted();
        assert_eq!(g.cell_height(Vec2::new(100.4, 10.0)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(100.375, 10.0)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(100.37, 10.0)), 1.0);
        assert_eq!(g.cell_height(Vec2::new(100.0, 10.4)), 4.0, "row 1 from 10.375");
        assert_eq!(g.cell_height(Vec2::new(90.0, 0.0)), 1.0);
        assert_eq!(g.cell_height(Vec2::new(90.0, 10.4)), 4.0);
    }

    /// `CellHeight` (0x00A492D0) from `GetCellHeight` (0x00A473DF): a point past the far edge, column 3 from 101.375 or row 2
    /// from 10.875, reads 0 (0x00A492E6..0x00A492F9), not the last cell; so does a grid with no heights (0x00A492DD).
    #[test]
    fn get_cell_height_0x00a473a0_past_the_far_edge_or_without_heights_answers_0() {
        let g = placed_counted();
        assert_eq!(g.cell_height(Vec2::new(101.3, 10.0)), 3.0, "the last column");
        assert_eq!(g.cell_height(Vec2::new(101.4, 10.0)), 0.0);
        assert_eq!(g.cell_height(Vec2::new(100.0, 10.9)), 0.0);
        assert_eq!(g.cell_height(Vec2::new(500.0, 500.0)), 0.0);
        let bare = placed(Vec::new());
        assert_eq!(bare.cell_height(Vec2::new(100.0, 10.0)), 0.0);
    }

    /// `CellPosition` (0x00A49B70): a cell off the grid (row at or past the rows, column at or past the columns, either
    /// negative) answers the grid's base point as copied in first (0x00A49B76-0x00A49B8D), its z the base's own (+0x8).
    #[test]
    fn cell_position_0x00a49b70_off_the_grid_answers_the_base_point() {
        let g = placed(vec![16; 6]);
        for (row, column) in [(2, 0), (0, 3), (-1, 0), (0, -1), (-1, -1), (5, 5)] {
            assert_eq!(
                g.cell_position(row, column),
                Vec3::new(100.0, 10.0, 5.0),
                "({row}, {column})"
            );
        }
    }

    /// `CellPosition` (0x00A49B70): x is column * cell + padding + base x (0x00A49BA9-0x00A49BB4); the row plays no part.
    #[test]
    fn cell_position_0x00a49b70_x_is_the_column_times_the_cell_plus_padding_and_base() {
        let g = placed(vec![0; 6]);
        assert_eq!(g.cell_position(0, 0).x, 100.125);
        assert_eq!(g.cell_position(0, 2).x, 101.125);
        assert_eq!(g.cell_position(1, 2).x, 101.125);
    }

    /// `CellPosition` (0x00A49B70): y is row * cell + padding + base y (0x00A49BB6-0x00A49BC2); the column plays no part.
    #[test]
    fn cell_position_0x00a49b70_y_is_the_row_times_the_cell_plus_padding_and_base() {
        let g = placed(vec![0; 6]);
        assert_eq!(g.cell_position(0, 0).y, 10.125);
        assert_eq!(g.cell_position(1, 0).y, 10.625);
        assert_eq!(g.cell_position(1, 2).y, 10.625);
    }

    /// `CellPosition` (0x00A49B70) with no trace takes its z from `CellHeight` (0x00A49BC9): the cell's stored height in
    /// sixteenths, negative included, not the base's z; on a grid with no heights 0 (`CellHeight` 0x00A492DD).
    #[test]
    fn cell_position_0x00a49b70_z_is_the_cell_height_not_the_base() {
        let g = placed(vec![0, 0, 0, 0, 8, -32]);
        assert_eq!(g.cell_position(1, 2).z, -2.0);
        assert_eq!(g.cell_position(1, 1).z, 0.5);
        assert_eq!(g.cell_position(0, 0).z, 0.0);
        let bare = placed(Vec::new());
        assert_eq!(bare.cell_position(1, 2), Vec3::new(101.125, 10.625, 0.0));
    }

    /// `CellHeightDifference` (0x00A49320): a grid with no heights (+0x40 null) answers `s_infinityCellHeight`
    /// (0x00C4C0D0) for any two cells, even two on the grid and a cell against itself (0x00A49325-0x00A4932E).
    #[test]
    fn cell_height_difference_0x00a49320_a_grid_without_heights_answers_infinity() {
        let g = heighted(2, 3, Vec::new());
        assert_eq!(g.height_difference((0, 0), (1, 2)), INFINITY_CELL_HEIGHT);
        assert_eq!(g.height_difference((1, 1), (1, 1)), INFINITY_CELL_HEIGHT);
    }

    /// `CellHeightDifference` (0x00A49320): a first cell off the grid (row at or past the rows, column at or past the
    /// columns, either negative) answers `s_infinityCellHeight` (0x00A4933B-0x00A4934E), not the second cell's height.
    #[test]
    fn cell_height_difference_0x00a49320_a_first_cell_off_the_grid_answers_infinity() {
        let g = heighted(2, 3, vec![16; 12]);
        assert_eq!(g.height_difference((1, 2), (0, 0)), 0.0, "both on the grid");
        for off in [(2, 0), (0, 3), (-1, 0), (0, -1), (1, -1)] {
            assert_eq!(g.height_difference(off, (0, 0)), INFINITY_CELL_HEIGHT, "{off:?}");
        }
    }

    /// `CellHeightDifference` (0x00A49320): a second cell off the grid in any of the same ways answers
    /// `s_infinityCellHeight` (0x00A49357-0x00A49367), not the first cell's height.
    #[test]
    fn cell_height_difference_0x00a49320_a_second_cell_off_the_grid_answers_infinity() {
        let g = heighted(2, 3, vec![16; 12]);
        for off in [(2, 0), (0, 3), (-1, 0), (0, -1), (1, -1)] {
            assert_eq!(g.height_difference((0, 0), off), INFINITY_CELL_HEIGHT, "{off:?}");
        }
    }

    /// `CellHeightDifference` (0x00A49320): two cells on the grid answer the absolute difference of their signed stored
    /// heights (MOVSX 0x00A49377/0x00A4937D, SUB 0x00A49381, abs 0x00A49383-0x00A49386) times 0.0625 m (0x00B4A148):
    /// never negative, the same either way round, 0 for a cell against itself.
    #[test]
    fn cell_height_difference_0x00a49320_is_the_absolute_difference_in_sixteenths() {
        let g = heighted(1, 4, vec![24, -8, i16::MAX, i16::MIN]);
        assert_eq!(g.height_difference((0, 0), (0, 1)), 2.0);
        assert_eq!(g.height_difference((0, 1), (0, 0)), 2.0);
        assert_eq!(g.height_difference((0, 1), (0, 1)), 0.0);
        assert_eq!(
            g.height_difference((0, 2), (0, 3)),
            4095.9375,
            "the whole i16 span, exact"
        );
        assert_eq!(g.height_difference((0, 3), (0, 2)), 4095.9375);
    }

    /// `CellHeightDifference` (0x00A49320): cell (row, column) is entry row * columns + column, the columns the stride
    /// (0x00A4936F-0x00A4937D).
    #[test]
    fn cell_height_difference_0x00a49320_reads_row_by_row() {
        let g = heighted(2, 3, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(g.height_difference((0, 0), (1, 0)), 0.1875);
        assert_eq!(g.height_difference((0, 0), (0, 2)), 0.125);
        assert_eq!(g.height_difference((0, 1), (1, 2)), 0.25);
    }

    /// `Pathfinder::CanWalkStraight` (0x00A4BB80) asks `CellHeightDifference` (0x00A4BDF1) of each sample's cell against
    /// the one before, the first against itself, and fails over 0.5 m (0x00A4BDF6-0x00A4BE01): on a grid with no heights
    /// every straight walk fails, even a walk that does not leave its cell.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_grid_without_heights_walks_nowhere() {
        let mut g = heighted(10, 10, vec![0; 100]);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        assert!(g.direct(a, b, NARROW));
        assert!(g.direct(a, a, NARROW));
        g.heights = Arc::new(Vec::new());
        assert!(!g.direct(a, b, NARROW));
        assert!(!g.direct(a, a, NARROW), "the first sample against itself");
        assert!(!g.direct_flagged(a.extend(0.0), b.extend(0.0), NARROW, true, true));
    }

    /// `Pathfinder::CanWalkStraight` (0x00A4BB80): a rise of 0.5 m between neighbouring samples' cells is walked, a
    /// sixteenth more is not (FCOMP with 0x00B59324, `TEST AH,0x41`: only greater fails), and a drop is as a rise.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_half_metre_rise_between_samples_is_walked_and_no_more() {
        let mut g = heighted(10, 10, vec![0; 100]);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let step_to = |g: &mut WalkGrid, sixteenths: i16| {
            let mut heights = vec![0; 100];
            for c in 5..10 {
                heights[5 * 10 + c] = sixteenths;
            }
            g.heights = Arc::new(heights);
        };
        step_to(&mut g, 8);
        assert!(g.direct(a, b, NARROW), "up 0.5 m");
        assert!(g.direct(b, a, NARROW), "down 0.5 m");
        step_to(&mut g, 9);
        assert!(!g.direct(a, b, NARROW), "up 9/16 m");
        assert!(!g.direct(b, a, NARROW), "down 9/16 m");
    }

    /// A 2 by 2 grid of half-metre cells whose base is (100, 10) and whose padding is 0.1 m, for `RowOfPoint`'s tests.
    fn offset_grid() -> WalkGrid {
        let mut g = make(vec![0u8; 4], 2);
        g.base = Vec2::new(100.0, 10.0);
        g.padding = 0.1;
        g
    }

    /// `RowOfPoint` (0x00A49410): the row is the point's y (point+0x4, 0x00A49414) against the base's y (+0x4,
    /// 0x00A4941A); the point's x plays no part.
    #[test]
    fn row_of_point_0x00a49410_reads_the_points_y_alone() {
        let g = offset_grid();
        for x in [-1000.0, 0.0, 100.0, 10.4, 1.0e12, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(x, 10.4)).0, 1, "x {x}");
        }
    }

    /// `RowOfPoint` (0x00A49410): trunc((y - padding - base y) / cell + 0.5) (0x00A49417-0x00A49426, the 0.5 the double
    /// at 0x00AE70F8): with a padding of 0.1 and cells of 0.5 the rows change at base + 0.1 + (k - 0.5) * 0.5.
    #[test]
    fn row_of_point_0x00a49410_subtracts_padding_and_base_and_rounds_at_half_a_cell() {
        let g = offset_grid();
        // (10.3 - 0.1 - 10) / 0.5 + 0.5 = 0.9; 10.4 gives 1.1; 10.8 gives 1.9; 10.9 gives 2.1.
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.3)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.4)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.8)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.9)).0, 2);
    }

    /// `RowOfPoint` (0x00A49410): a point below the first row, whose index is negative, reads row 0 (0x00A4942B-0x00A49435).
    #[test]
    fn row_of_point_0x00a49410_below_the_base_reads_row_0() {
        let g = offset_grid();
        // (9 - 0.1 - 10) / 0.5 + 0.5 = -1.7.
        assert_eq!(g.point_cell(Vec2::new(100.0, 9.0)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(100.0, -1000.0)).0, 0);
    }

    /// `RowOfPoint` (0x00A49410): a y past the 32-bit range of rows, infinite or NaN reads row 0, not the last row:
    /// `_ftol2_sse` (0x008E34F0, at 0x00A49426) answers 0x80000000 and the negative clamp zeroes it.
    #[test]
    fn row_of_point_0x00a49410_a_y_past_the_integer_range_reads_row_0() {
        let g = offset_grid();
        for y in [1.0e12, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(100.0, y)).0, 0, "y {y}");
        }
    }

    /// `RowOfPoint` (0x00A49410) clamps only below: the index from `_ftol2_sse` (0x00A49426) is ANDed with 0 when negative
    /// and with -1 otherwise (0x00A4942B-0x00A49435), then returned. A point past the far edge reads its row as computed,
    /// so the cell it names is off the grid (`CellKind` 0x00A49070 answers 9 there).
    #[test]
    fn row_of_point_0x00a49410_has_no_upper_clamp() {
        let g = offset_grid();
        // (15.1 - 0.1 - 10) / 0.5 + 0.5 = 10.5.
        let (row, column) = g.point_cell(Vec2::new(100.0, 15.1));
        assert_eq!(row, 10);
        assert!(row >= g.rows);
        assert_eq!(g.kind(row, column), OFF_GRID);
    }

    /// `RowOfPoint` (0x00A49410) truncates the shifted value toward zero (`_ftol2_sse` at 0x00A49426): a value in
    /// [k, k + 1) reads row k, a value of exactly k included.
    #[test]
    fn row_of_point_0x00a49410_truncates_to_the_row_below() {
        let g = make(vec![0u8; 4], 2);
        // Base 0, padding a quarter, cells of a half: the shifted value is 2y exactly.
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.0)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.49)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.5)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.99)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(0.0, 1.0)).0, 2);
    }

    /// `ColumnOfPoint` (0x00A49440): the column is the point's x (point+0x0, 0x00A49444) against the base's x (+0x0,
    /// 0x00A49449); the point's y plays no part.
    #[test]
    fn column_of_point_0x00a49440_reads_the_points_x_alone() {
        let g = offset_grid();
        for y in [-1000.0, 0.0, 10.0, 100.4, 1.0e12, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(100.4, y)).1, 1, "y {y}");
        }
    }

    /// `ColumnOfPoint` (0x00A49440): trunc((x - padding - base x) / cell + 0.5) (0x00A49446-0x00A49454, the 0.5 the double
    /// at 0x00AE70F8): with a padding of 0.1 and cells of 0.5 the columns change at base + 0.1 + (k - 0.5) * 0.5.
    #[test]
    fn column_of_point_0x00a49440_subtracts_padding_and_base_and_rounds_at_half_a_cell() {
        let g = offset_grid();
        // (100.3 - 0.1 - 100) / 0.5 + 0.5 = 0.9; 100.4 gives 1.1; 100.8 gives 1.9; 100.9 gives 2.1.
        assert_eq!(g.point_cell(Vec2::new(100.3, 10.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(100.4, 10.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(100.8, 10.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(100.9, 10.0)).1, 2);
    }

    /// `ColumnOfPoint` (0x00A49440): a point left of the first column, whose index is negative, reads column 0
    /// (0x00A49459-0x00A49463).
    #[test]
    fn column_of_point_0x00a49440_left_of_the_base_reads_column_0() {
        let g = offset_grid();
        // (99 - 0.1 - 100) / 0.5 + 0.5 = -1.7.
        assert_eq!(g.point_cell(Vec2::new(99.0, 10.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(-1000.0, 10.0)).1, 0);
    }

    /// `ColumnOfPoint` (0x00A49440): an x past the 32-bit range of columns, infinite or NaN reads column 0, not the last:
    /// `_ftol2_sse` (0x008E34F0, at 0x00A49454) answers 0x80000000 and the negative clamp zeroes it.
    #[test]
    fn column_of_point_0x00a49440_an_x_past_the_integer_range_reads_column_0() {
        let g = offset_grid();
        for x in [1.0e12, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(x, 10.0)).1, 0, "x {x}");
        }
    }

    /// `ColumnOfPoint` (0x00A49440) clamps only below: the index from `_ftol2_sse` (0x00A49454) is ANDed with 0 when
    /// negative and with -1 otherwise (0x00A49459-0x00A49463), then returned. A point past the far edge reads its column
    /// as computed, so the cell it names is off the grid (`CellKind` 0x00A49070 answers 9 there).
    #[test]
    fn column_of_point_0x00a49440_has_no_upper_clamp() {
        let g = offset_grid();
        // (105.1 - 0.1 - 100) / 0.5 + 0.5 = 10.5.
        let (row, column) = g.point_cell(Vec2::new(105.1, 10.0));
        assert_eq!(column, 10);
        assert!(column >= g.columns);
        assert_eq!(g.kind(row, column), OFF_GRID);
    }

    /// `ColumnOfPoint` (0x00A49440) truncates the shifted value toward zero (`_ftol2_sse` at 0x00A49454): a value in
    /// [k, k + 1) reads column k, a value of exactly k included.
    #[test]
    fn column_of_point_0x00a49440_truncates_to_the_column_below() {
        let g = make(vec![0u8; 4], 2);
        // Base 0, padding a quarter, cells of a half: the shifted value is 2x exactly.
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(0.49, 0.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(0.5, 0.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(0.99, 0.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(1.0, 0.0)).1, 2);
    }

    /// The callers take a point's cell as (`RowOfPoint` 0x00A49410 of y, `ColumnOfPoint` 0x00A49440 of x), each against
    /// its own base: rows and columns are not swapped.
    #[test]
    fn row_and_column_of_point_take_y_and_x_against_their_own_bases() {
        let g = offset_grid();
        assert_eq!(g.point_cell(Vec2::new(100.9, 10.3)), (0, 2));
        assert_eq!(g.point_cell(Vec2::new(100.3, 10.9)), (2, 0));
    }

    /// `CCArea::GetGridHeightAt` (0x0073DE20) is `GetCellHeight` (its tail call at 0x0073DE3C): a point below the grid's base
    /// reads the first row and column's height, where the plain floor of the cell would fall off the grid and read 0.
    #[test]
    fn get_grid_height_at_0x0073de20_reads_the_first_cell_below_the_base() {
        /// Fixture: the grid's side in cells (a 2 by 2 grid).
        const SIDE: i32 = 2;
        /// Fixture: the first cell's stored height.
        const FIRST_HEIGHT: i16 = 4;
        /// Fixture: metres a stored height unit stands for.
        const UNIT: f32 = 0.5;
        /// Fixture: a point below the grid's base in x and y.
        const BELOW: f32 = -3.0;
        let mut g = make(vec![0u8; (SIDE * SIDE) as usize], SIDE);
        g.heights = Arc::new(vec![FIRST_HEIGHT, 0, 0, 0]);
        g.height_unit = UNIT;
        let first = f32::from(FIRST_HEIGHT) * UNIT;
        assert_eq!(g.grid_height_at(Vec2::new(BELOW, BELOW)), first);
        assert_eq!(
            g.ground(Vec2::new(BELOW, BELOW)),
            0.0,
            "the plain floor falls off the grid"
        );
    }

    /// `CCArea::GetGridHeightAt` (0x0073DE20) through `GetCellHeight` (0x00A473A0): past the far edge `CellHeight`
    /// (0x00A492D0) answers 0, not the last cell's height (only the near side clamps). A grid of no rows or columns answers 0
    /// everywhere (0x00A473BB, 0x00A473C1).
    #[test]
    fn get_grid_height_at_0x0073de20_answers_0_past_the_far_edge_and_on_an_empty_grid() {
        let g = placed_counted();
        assert_eq!(g.grid_height_at(Vec2::new(101.3, 10.0)), 3.0, "the last column");
        assert_eq!(g.grid_height_at(Vec2::new(101.4, 10.0)), 0.0, "past the last column");
        assert_eq!(g.grid_height_at(Vec2::new(100.0, 10.9)), 0.0, "past the last row");
        for (rows, columns) in [(0, 2), (2, 0)] {
            let empty = heighted(rows, columns, vec![16; 4]);
            assert_eq!(empty.grid_height_at(Vec2::new(0.25, 0.25)), 0.0, "{rows} by {columns}");
        }
    }

    /// A 10 by 10 grid of 0.5 m cells, all kind 0 but a wall of kind 7 across column 5 from row 2 up,
    /// and one kind 7 cell a creature stands on at (2, 2).
    fn grid() -> WalkGrid {
        let mut bytes = vec![0u8; 100];
        for row in 2..10 {
            bytes[row * 10 + 5] = 7;
        }
        bytes[2 * 10 + 2] = 7;
        make(bytes, 10)
    }

    /// WalkLine's radius is the controller's +4, the stamp radius max(0.6 x PersonalSpace, 0.1) (0x00A62730).
    #[test]
    fn the_walk_lines_radius_is_the_stamp_radius() {
        let m = |size: f32| Mover {
            size,
            class: 0,
            budget: None,
        };
        assert!((m(0.5).stamp_radius() - 0.3).abs() < 1e-6);
        assert!((m(0.0).stamp_radius() - 0.1).abs() < 1e-6);
    }

    #[test]
    fn nearest_free_rows_are_a_metre_apart_and_n_is_distance_over_half_a_cell() {
        // One free cell, 1.0 m along and 3.0 m across from `at`: the row at d = 1.0 reaches 4 metres across (n =
        // trunc(1.01 / 0.25)); the old cell-scaled row stopped at 1 m.
        let mut g = make(vec![8u8; 40 * 40], 40);
        g.set_kind(14, 12, 0);
        let at = g.centre(20, 10).xy();
        let found = g
            .nearest_free(at, Vec2::X, 3.0, Mover::default())
            .expect("the free cell");
        assert!(
            found.distance(at + Vec2::new(1.0, -3.0)) < 1e-4,
            "{found:?} from {at:?}"
        );
        assert_eq!(
            g.nearest_free(at, Vec2::X, 0.5, Mover::default()),
            None,
            "beyond the reach"
        );
    }

    #[test]
    fn nearest_free_0x0073e7f0_takes_a_zero_direction_as_plus_x() {
        // Vector3::Normalized (0x00451A30) gives (1, 0, 0) for a zero direction, so the first probe is a step along +x.
        // The probe a step along +x from `at` lands on the one free cell's centre.
        /// Fixture: the test grid's side in cells, all blocked but one.
        const SIDE: i32 = 40;
        /// Fixture: the row and column of its one free cell, mid-grid.
        const FREE: i32 = SIDE / 2;
        /// Fixture: a blocked cell's byte.
        const BLOCKED: u8 = 8;
        /// Fixture: how far the search may look.
        const REACH: f32 = 3.0;
        /// Fixture: how near the found point must be to the probe.
        const NEAR: f32 = 1e-4;
        let mut g = make(vec![BLOCKED; (SIDE * SIDE) as usize], SIDE);
        g.set_kind(FREE, FREE, 0);
        let probe = g.centre(FREE, FREE).xy();
        let at = probe - Vec2::X * (g.cell * 0.5);
        let found = g
            .nearest_free(at, Vec2::ZERO, REACH, Mover::default())
            .expect("the probe");
        assert!(found.distance(probe) < NEAR, "{found:?} against {probe:?}");
    }

    /// A grid of 0.5 m cells, 40 a side, all blocked but the cells given (row, column): a point is free only within a free
    /// cell, so where the search may land is plain.
    fn blocked_but(free: &[(i32, i32)]) -> WalkGrid {
        let mut g = make(vec![8u8; 40 * 40], 40);
        for &(row, column) in free {
            g.set_kind(row, column, 0);
        }
        g
    }

    #[test]
    fn nearest_free_0x0073e7f0_answers_its_first_probe_half_a_cell_along_the_unit_direction() {
        // Open ground: `at` itself is free, yet the answer is the first probe, one step (half a cell) along the direction
        // made a unit (0x0073E842, 0x0073E8B1); a long direction steps no farther.
        let g = make(vec![0u8; 40 * 40], 40);
        let at = g.centre(20, 20).xy();
        let found = g
            .nearest_free(at, Vec2::new(0.0, -4.0), 3.0, Mover::default())
            .expect("the probe");
        assert!(found.distance(at + Vec2::new(0.0, -0.25)) < 1e-4, "{found:?}");
    }

    #[test]
    fn nearest_free_0x0073e7f0_tries_a_row_from_minus_n_upward_its_points_a_metre_apart() {
        // At d = 0.5, n = trunc(0.51 / 0.25) = 2; the points are at + (0.5, 0) + k (0, -1), k from -2 up. Free points at
        // k = -1 (y + 1) and k = +1 (y - 1): the one at k = -1 is tried first and wins.
        let g = blocked_but(&[(22, 11), (18, 11)]);
        let at = g.centre(20, 10).xy();
        let found = g.nearest_free(at, Vec2::X, 3.0, Mover::default()).expect("a row point");
        assert!(found.distance(g.centre(22, 11).xy()) < 1e-4, "{found:?}");
    }

    #[test]
    fn nearest_free_0x0073e7f0_takes_a_nearer_rows_far_point_before_a_farther_rows_middle() {
        // The row at d = 0.5 reaches k = -2 (2 m across, about 2.06 m from `at`) before the row at d = 1.0 is tried, whose
        // middle is only 1 m away.
        let g = blocked_but(&[(24, 11), (20, 12)]);
        let at = g.centre(20, 10).xy();
        let found = g.nearest_free(at, Vec2::X, 3.0, Mover::default()).expect("a row point");
        assert!(found.distance(g.centre(24, 11).xy()) < 1e-4, "{found:?}");
    }

    #[test]
    fn nearest_free_0x0073e7f0_tries_rows_while_the_distance_is_at_most_the_reach() {
        // The only free point is the middle of the row at d = 1.0 (four steps summed): a reach of exactly 1.0 tries that
        // row (0x0073EA10 continues on equal), one just under it stops a row short, and GetSafeLocation's rings within it
        // miss the point.
        let g = blocked_but(&[(20, 12)]);
        let at = g.centre(20, 10).xy();
        let found = g
            .nearest_free(at, Vec2::X, 1.0, Mover::default())
            .expect("the row at the reach");
        assert!(found.distance(g.centre(20, 12).xy()) < 1e-4, "{found:?}");
        assert_eq!(g.nearest_free(at, Vec2::X, 0.9, Mover::default()), None);
    }

    #[test]
    fn nearest_free_0x0073e7f0_skips_a_free_point_its_ray_refuses() {
        // IsLocationSafe (0x0073DE70) is IsFree and the ray: open ground with the first probe refused by the ray, so the
        // next candidate wins, the row at d = 0.25 (n = trunc(0.26 / 0.25) = 1) at k = -1, a metre across.
        let g = make(vec![0u8; 40 * 40], 40);
        let at = g.centre(20, 20).xy();
        let probe = at + Vec2::new(0.25, 0.0);
        let found = g
            .nearest_free_with(at, Vec2::X, 3.0, Mover::default(), &|p| p.distance(probe) > 1e-4)
            .expect("the next candidate");
        assert!(found.distance(at + Vec2::new(0.25, 1.0)) < 1e-4, "{found:?}");
    }

    #[test]
    fn nearest_free_0x0073e7f0_ends_in_get_safe_location_about_at_itself() {
        // The ray passes `at` alone, and no row reaches `at` (each lies a step or more along the direction): only
        // GetSafeLocation about `at` (0x0073EA3E, minimum radius 0, the same IsLocationSafe) can answer it, and does where
        // `at`'s cell is free. The first probe, on the free cell's edge, is free by IsFree (0x00A46FC0) but refused by the
        // ray. With `at` blocked, the ray alone does not make it the answer: nothing is found.
        let only_at = |at: Vec2| move |p: Vec2| p.distance(at) < 1e-4;
        let g = blocked_but(&[(20, 10)]);
        let at = g.centre(20, 10).xy();
        let found = g
            .nearest_free_with(at, Vec2::X, 3.0, Mover::default(), &only_at(at))
            .expect("at itself");
        assert!(found.distance(at) < 1e-4, "{found:?}");
        let walled = blocked_but(&[]);
        let refused = walled.nearest_free_with(at, Vec2::X, 3.0, Mover::default(), &only_at(at));
        assert_eq!(refused, None);
    }

    #[test]
    fn nearest_free_0x0073e7f0_finds_ground_behind_at_by_get_safe_locations_rings_within_the_reach() {
        // The rows lie only ahead of `at`; a free point a metre behind it is found by GetSafeLocation's square ring of
        // radius 1.0, with the same reach (0x0073EA3E). A reach under a metre finds nothing.
        let g = blocked_but(&[(20, 8)]);
        let at = g.centre(20, 10).xy();
        let found = g
            .nearest_free(at, Vec2::X, 1.0, Mover::default())
            .expect("the ring point");
        assert!(found.distance(g.centre(20, 8).xy()) < 1e-4, "{found:?}");
        assert_eq!(g.nearest_free(at, Vec2::X, 0.9, Mover::default()), None);
    }

    #[test]
    fn fan_search_turns_by_its_jitter_as_radians_and_takes_a_reach_under_the_step() {
        let g = make(vec![0u8; 40 * 40], 40);
        let m = Mover::default();
        let centre = g.centre(20, 20).xy();
        let mut seen = (f32::MAX, f32::MIN);
        // One stream for every search, as the engine's is (0x00C36C10 is process-wide).
        let mut rng = Randoms::default();
        for i in 0..400 {
            let start = centre + Vec2::new(i as f32 * 0.003, (i % 7) as f32 * 0.011);
            let p = fan_search(&g, start, Vec2::X, 0.1, m, &mut rng).expect("free ground");
            // d = min(step, reach): the first candidate, a = 0, is at the jitter.
            assert!((p.distance(start) - 0.1).abs() < 1e-4);
            // The jitter, a whole number from -45 to 14, is the turn in radians (0x0073E147 adds it to radians as it is).
            let angle = (p - start).y.atan2((p - start).x);
            let whole = (-45..=14)
                .map(|j| (angle - j as f32).rem_euclid(std::f32::consts::TAU))
                .map(|off| off.min(std::f32::consts::TAU - off))
                .fold(f32::MAX, f32::min);
            assert!(whole < 1e-3, "{angle} is no whole number of radians from -45 to 14");
            seen = (seen.0.min(angle), seen.1.max(angle));
        }
        // Whole radians land all round the start, where whole degrees stayed between -45 and 14 degrees.
        assert!(seen.0 < -2.0 && seen.1 > 2.0, "{seen:?}");
    }

    /// Fixture: the side of an open grid, in cells.
    const OPEN_SIDE: i32 = 40;
    /// Fixture: the row the walkers stand in and the column the fan search starts from, the grid's middle.
    const MIDDLE: i32 = OPEN_SIDE / 2;
    /// Fixture: the column of a walk's start.
    const WEST: i32 = 5;
    /// Fixture: the column of a walk's goal.
    const EAST: i32 = 30;
    /// Fixture: a cell kind that blocks (a wall's, 9).
    const BLOCKED_KIND: u8 = 9;
    /// Fixture: how far past the start a wall stands, in metres.
    const WALL_AT: f32 = 0.01;

    /// FanSearch (0x0073DF70) takes a candidate only when IsLocationSafe's ray and the segment from the start both pass
    /// (0x0073E1B4 then 0x0073E1DC): a start against a shut door or a wall, its goal beyond, is not given a spot across it.
    #[test]
    fn fan_search_0x0073df70_refuses_a_candidate_across_a_wall_from_the_start() {
        let g = make(vec![0u8; (OPEN_SIDE * OPEN_SIDE) as usize], OPEN_SIDE);
        let m = Mover::default();
        let start = g.centre(MIDDLE, MIDDLE).xy();
        let mut rng = Randoms::default();
        let open = g
            .fan_search_with(start, Vec2::X, START_REACH, m, &mut rng, &|_| true, &|_| true)
            .expect("free ground");
        assert!(open.x > start.x, "toward the goal when nothing is in the way: {open:?}");
        let wall = start.x + WALL_AT;
        let behind = g
            .fan_search_with(
                start,
                Vec2::X,
                START_REACH,
                m,
                &mut Randoms::default(),
                &|_| true,
                &|p| p.x <= wall,
            )
            .expect("the near side");
        assert!(behind.x <= wall, "{behind:?}");
        let unsafe_ray = g
            .fan_search_with(
                start,
                Vec2::X,
                START_REACH,
                m,
                &mut Randoms::default(),
                &|p| p.x <= wall,
                &|_| true,
            )
            .expect("the near side");
        assert!(unsafe_ray.x <= wall, "IsLocationSafe's ray refuses too: {unsafe_ray:?}");
    }

    /// Fixture: the multiplier of `g_randomSymmetricSeed`'s generator (`IMUL EAX, EAX, 0x343fd` at 0x0073E0B2).
    const SYMMETRIC_MULTIPLIER: u32 = 0x343FD;
    /// Fixture: its increment (`ADD EAX, 0x269ec3` at 0x0073E0B8).
    const SYMMETRIC_INCREMENT: u32 = 0x0026_9EC3;

    /// The first `n` jitters FanSearch draws from a stream at 0 (0x00C36C10 at launch), as the exe makes them: the seed
    /// stepped, its bits 16 to 30 (0x0073E0C2, 0x0073E0C5) modulo 60 less 45 (0x0073E0CC..0x0073E0EC).
    fn fan_jitters(n: usize) -> Vec<f64> {
        let mut seed = 0u32;
        (0..n)
            .map(|_| {
                seed = seed
                    .wrapping_mul(SYMMETRIC_MULTIPLIER)
                    .wrapping_add(SYMMETRIC_INCREMENT);
                f64::from(((seed >> 16) & 0x7FFF) as i32 % JITTER_SPAN as i32 - JITTER_OFFSET)
            })
            .collect()
    }

    /// Every candidate FanSearch asks IsLocationSafe about, in its order, when none passes.
    fn fan_candidates(g: &WalkGrid, start: Vec2, dir: Vec2, reach: f32, rng: &mut Randoms) -> Vec<Vec2> {
        let seen = std::cell::RefCell::new(Vec::new());
        let found = g.fan_search_with(
            start,
            dir,
            reach,
            Mover::default(),
            rng,
            &|p| {
                seen.borrow_mut().push(p);
                false
            },
            &|_| true,
        );
        assert_eq!(found, None);
        seen.into_inner()
    }

    /// The point FanSearch makes at distance `d` and turn `angle` from a unit `dir` (`Vector3::RotateAboutAxis` about Z).
    fn fan_point(start: Vec2, dir: Vec2, d: f32, angle: f64) -> Vec2 {
        let (s, c) = f64::from(angle as f32).sin_cos();
        let (x, y) = (f64::from(dir.x), f64::from(dir.y));
        start + Vec2::new((c * x - s * y) as f32, (s * x + c * y) as f32) * d
    }

    fn assert_near(p: Vec2, q: Vec2) {
        assert!(p.distance(q) < 1e-4, "{p:?} against {q:?}");
    }

    /// The open fan grid's middle, its 0.5 m cells a 0.25 m step (`GetGridCellSize` 0x0073DE50 times 0.5 at 0x0073DFA0).
    fn fan_grid() -> (WalkGrid, Vec2) {
        let g = make(vec![0u8; (OPEN_SIDE * OPEN_SIDE) as usize], OPEN_SIDE);
        let start = g.centre(MIDDLE, MIDDLE).xy();
        (g, start)
    }

    /// FanSearch with a step of 0 or less (0x0073DFAC..0x0073DFB5) finds nothing at once: no candidate is asked about and
    /// no jitter drawn.
    #[test]
    fn fan_search_0x0073df70_with_no_step_finds_nothing_and_draws_nothing() {
        let (mut g, start) = fan_grid();
        g.cell = 0.0;
        let mut rng = Randoms::default();
        assert!(fan_candidates(&g, start, Vec2::X, START_REACH, &mut rng).is_empty());
        assert_eq!(rng, Randoms::default());
    }

    /// The rings are at min(step, reach) (0x0073DFFF..0x0073E00E), then a step further each while the distance is at
    /// most the reach (0x0073E052, 0x0073E2F6): a reach of 1 m at a 0.25 m step gives 0.25, 0.5, 0.75 and 1.0 (the last
    /// taken, being equal); a reach of 0.3 m the first alone; a reach under the step one ring at the reach.
    #[test]
    fn fan_search_0x0073df70_rings_run_a_step_apart_out_to_the_reach() {
        let (g, start) = fan_grid();
        let rings = |reach: f32| {
            let mut ds: Vec<f32> = Vec::new();
            for p in fan_candidates(&g, start, Vec2::X, reach, &mut Randoms::default()) {
                let d = p.distance(start);
                if ds.last().is_none_or(|&l| (l - d).abs() > 1e-4) {
                    ds.push(d);
                }
            }
            ds
        };
        let close = |a: Vec<f32>, b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        assert!(close(rings(1.0), &[0.25, 0.5, 0.75, 1.0]), "{:?}", rings(1.0));
        assert!(close(rings(0.3), &[0.25]), "{:?}", rings(0.3));
        assert!(close(rings(0.1), &[0.1]), "{:?}", rings(0.1));
    }

    /// The candidates on a ring at d are trunc(360 step / (8 d)) degrees apart (0x0073E05F..0x0073E081), held between 5
    /// and 120 (0x0073E086..0x0073E0A9), from 0 to under 180 (0x0073E2D6), each but 0..5 with its mirror: at d = step
    /// 45 degrees (0, 45, 90, 135: 7 candidates), at 0.5 m 22 (17), at 0.75 m 15 (23), at 1 m 11 (33); at 0.05 m the 225
    /// is held to 120 (0, 120: 3), at 2.5 m the 4.5 is raised to 5 (36 angles, 34 mirrors: 70 candidates, not 88).
    #[test]
    fn fan_search_0x0073df70_spaces_its_candidates_by_the_ring_and_clamps_the_spacing() {
        let (g, start) = fan_grid();
        let count = |reach: f32, d: f32| {
            fan_candidates(&g, start, Vec2::X, reach, &mut Randoms::default())
                .iter()
                .filter(|p| (p.distance(start) - d).abs() < 1e-4)
                .count()
        };
        assert_eq!(count(1.0, 0.25), 7);
        assert_eq!(count(1.0, 0.5), 17);
        assert_eq!(count(1.0, 0.75), 23);
        assert_eq!(count(1.0, 1.0), 33);
        assert_eq!(count(0.05, 0.05), 3);
        assert_eq!(count(2.5, 2.5), 70);
        // The spacing at 0.05 m is the 120 degrees, not 225: the second candidate is 120 degrees past the first.
        let j = fan_jitters(1)[0];
        let held = fan_candidates(&g, start, Vec2::X, 0.05, &mut Randoms::default());
        assert_near(held[1], fan_point(start, Vec2::X, 0.05, 120.0 * RADIANS_PER_DEGREE + j));
        assert_near(held[2], fan_point(start, Vec2::X, 0.05, j - 120.0 * RADIANS_PER_DEGREE));
    }

    /// One jitter is drawn from `g_randomSymmetricSeed` per ring (0x0073E0AD..0x0073E0EF), before its candidates, and
    /// turns the whole ring by that whole number taken as radians (`FADD` at 0x0073E147): each ring's first candidate
    /// lies at its own draw. A search of 4 rings leaves the stream 4 draws on.
    #[test]
    fn fan_search_0x0073df70_draws_one_jitter_per_ring_and_turns_by_it_as_radians() {
        let (g, start) = fan_grid();
        let mut rng = Randoms::default();
        let all = fan_candidates(&g, start, Vec2::X, 1.0, &mut rng);
        let jitters = fan_jitters(4);
        let firsts: Vec<Vec2> = [0usize, 7, 7 + 17, 7 + 17 + 23].iter().map(|&i| all[i]).collect();
        for ((p, d), j) in firsts.iter().zip([0.25f32, 0.5, 0.75, 1.0]).zip(&jitters) {
            assert_near(*p, fan_point(start, Vec2::X, d, *j));
        }
        let mut drawn = Randoms::default();
        for _ in 0..4 {
            drawn.symmetric_stream_below(JITTER_SPAN);
        }
        assert_eq!(rng, drawn);
    }

    /// The candidates are taken angle by angle, the + side (a radians past the jitter) before its mirror (the jitter less
    /// a radians, `FSUB` at 0x0073E21D), the mirror only for a over 5 (`CMP EBX, 0x5` at 0x0073E1E9): at d = step, the
    /// jitter j, the order is j, j + 45, j - 45, j + 90, j - 90, j + 135, j - 135 degrees.
    #[test]
    fn fan_search_0x0073df70_tries_each_angle_then_its_mirror() {
        let (g, start) = fan_grid();
        let all = fan_candidates(&g, start, Vec2::X, 0.25, &mut Randoms::default());
        let j = fan_jitters(1)[0];
        let k = RADIANS_PER_DEGREE;
        let want = [
            j,
            j + 45.0 * k,
            j - 45.0 * k,
            j + 90.0 * k,
            j - 90.0 * k,
            j + 135.0 * k,
            j - 135.0 * k,
        ];
        assert_eq!(all.len(), want.len());
        for (p, a) in all.iter().zip(want) {
            assert_near(*p, fan_point(start, Vec2::X, 0.25, a));
        }
    }

    /// The direction's x and y are made a unit by `Vector3::Normalized` (0x00451A30 at 0x0073DFF0) before they are turned:
    /// a long one turns as its unit does, a zero one as +x.
    #[test]
    fn fan_search_0x0073df70_turns_the_direction_made_a_unit() {
        let (g, start) = fan_grid();
        let j = fan_jitters(1)[0];
        let first = |dir: Vec2| fan_candidates(&g, start, dir, 0.25, &mut Randoms::default())[0];
        assert_near(first(Vec2::new(0.0, 3.0)), fan_point(start, Vec2::Y, 0.25, j));
        assert_near(first(Vec2::ZERO), fan_point(start, Vec2::X, 0.25, j));
    }

    /// The first candidate that passes IsLocationSafe (0x0073E1B4) and then the segment from the start
    /// (`IsSegmentClearExceptMover` at 0x0073E1DC) is the answer, and the search stops there (0x0073E312): the segment
    /// is asked only of a candidate the safe test passed, and a candidate it refuses is passed over for the next.
    #[test]
    fn fan_search_0x0073df70_takes_the_first_candidate_both_tests_pass() {
        let (g, start) = fan_grid();
        let all = fan_candidates(&g, start, Vec2::X, START_REACH, &mut Randoms::default());
        let (asked, lined) = (std::cell::Cell::new(0), std::cell::RefCell::new(Vec::new()));
        let found = g.fan_search_with(
            start,
            Vec2::X,
            START_REACH,
            Mover::default(),
            &mut Randoms::default(),
            &|_| {
                asked.set(asked.get() + 1);
                asked.get() >= 3
            },
            &|p| {
                lined.borrow_mut().push(p);
                lined.borrow().len() >= 2
            },
        );
        assert_eq!(found, Some(all[3]));
        assert_eq!(asked.get(), 4, "no candidate is asked after the winner");
        assert_eq!(*lined.borrow(), [all[2], all[3]], "the segment only of the safe ones");
    }

    /// RequestPath (0x0073EA80) repairs an end only on a call with no search answered or under way and an end not free
    /// (0x0073EC5D, 0x0073ECD9): the probe for the repairs' rays is needed then alone.
    #[test]
    fn request_path_0x0073ea80_needs_the_repair_rays_only_for_a_call_that_repairs_an_end() {
        let mut g = make(vec![0u8; (OPEN_SIDE * OPEN_SIDE) as usize], OPEN_SIDE);
        let m = Mover::default();
        let (a, b) = (g.centre(MIDDLE, WEST).xy(), g.centre(MIDDLE, EAST).xy());
        assert!(!g.ends_need_rays(&None, a, b, m), "both free");
        g.set_kind(MIDDLE, EAST, BLOCKED_KIND);
        assert!(g.ends_need_rays(&None, a, b, m), "the goal is blocked");
    }

    /// `CanStep` (0x00A455C0): a grid with no heights has an infinite height difference (0x00A45608), so no step is taken.
    #[test]
    fn can_step_0x00a455c0_a_grid_without_heights_allows_no_step() {
        let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        g.heights = Arc::new(Vec::new());
        assert!(!g.can_step(FROM_CELL, EAST_CELL));
        assert!(!g.can_step(FROM_CELL, FROM_CELL), "not even onto itself");
    }

    /// A grid of [`STEP_SIDE`] square, all kind 0, with heights in sixteenths of a metre (the 0.0625 of
    /// `CellHeightDifference` 0x00A49320, 0x00A49391).
    fn stepped_grid() -> WalkGrid {
        let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
        g.height_unit = 0.0625;
        g
    }

    /// Sets a cell's height in sixteenths of a metre.
    fn set_height(g: &mut WalkGrid, (r, c): (i32, i32), sixteenths: i16) {
        let mut heights = g.heights.as_ref().clone();
        heights[(r * g.columns + c) as usize] = sixteenths;
        g.heights = Arc::new(heights);
    }

    /// `CanStep` (0x00A455C0): open cells on level ground are stepped between (0x00A4560D returns 1).
    #[test]
    fn can_step_0x00a455c0_open_level_cells_are_stepped_between() {
        let g = stepped_grid();
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        assert!(g.can_step(EAST_CELL, FROM_CELL));
    }

    /// `CanStep` (0x00A455C0): the from cell needs only a kind under 9 (0x00A455D5), so a step out of a wall (8) is taken.
    #[test]
    fn can_step_0x00a455c0_steps_out_of_a_wall() {
        let mut g = stepped_grid();
        g.set_kind(FROM_CELL.0, FROM_CELL.1, KIND_WALL);
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        assert!(!g.can_step(EAST_CELL, FROM_CELL));
    }

    /// `CanStep` (0x00A455C0): a from cell off the grid is kind 9 (`CellKind` 0x00A49070), no step (0x00A455D7).
    #[test]
    fn can_step_0x00a455c0_no_step_from_off_the_grid() {
        let g = stepped_grid();
        assert_eq!(g.kind(-1, 0), OFF_GRID);
        assert!(!g.can_step((-1, 0), (0, 0)));
        assert!(!g.can_step((0, STEP_SIDE), (0, STEP_SIDE - 1)));
    }

    /// `CanStep` (0x00A455C0): the to cell's kind must be under 8 (0x00A455EA): 5, 6 and 7 are stepped onto, 8 and up and a
    /// cell off the grid (kind 9) are not.
    #[test]
    fn can_step_0x00a455c0_steps_onto_kinds_under_8_alone() {
        let mut g = stepped_grid();
        for kind in 0..16u8 {
            g.set_kind(EAST_CELL.0, EAST_CELL.1, kind);
            assert_eq!(g.can_step(FROM_CELL, EAST_CELL), kind < KIND_WALL, "kind {kind}");
        }
        assert!(g.can_step(FROM_CELL, FROM_CELL));
        assert!(!g.can_step((0, 0), (-1, 0)), "off the grid");
    }

    /// `CanStep` (0x00A455C0): a height difference of exactly 0.5 m (the float at 0x00B592B0) is stepped; a sixteenth more
    /// is not (0x00A45608 passes on less or equal).
    #[test]
    fn can_step_0x00a455c0_a_half_metre_rise_is_stepped_and_no_more() {
        let mut g = stepped_grid();
        set_height(&mut g, EAST_CELL, 8);
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        set_height(&mut g, EAST_CELL, 9);
        assert!(!g.can_step(FROM_CELL, EAST_CELL));
    }

    /// `CanStep` (0x00A455C0) over `CellHeightDifference`'s absolute value (0x00A49383-0x00A49386): a drop is refused as
    /// a rise is.
    #[test]
    fn can_step_0x00a455c0_refuses_a_drop_as_a_rise() {
        let mut g = stepped_grid();
        set_height(&mut g, FROM_CELL, 9);
        assert!(!g.can_step(FROM_CELL, EAST_CELL), "down 9/16 m");
        assert!(!g.can_step(EAST_CELL, FROM_CELL), "up 9/16 m");
        set_height(&mut g, FROM_CELL, 8);
        assert!(g.can_step(FROM_CELL, EAST_CELL), "down 0.5 m");
    }

    /// The fine search's diagonal (GetSuccessors 0x00A461A0) is refused where either orthogonal step fails `CanStep`
    /// (0x00A455C0), a height step included.
    #[test]
    fn a_diagonal_is_refused_where_an_orthogonal_step_fails_can_step() {
        let mut g = stepped_grid();
        let m = Mover::default();
        let diagonal = (FROM_CELL.0 + 1, FROM_CELL.1 + 1);
        assert!(g.step_ok(FROM_CELL, diagonal, m, true));
        set_height(&mut g, EAST_CELL, 9);
        assert!(!g.can_step(FROM_CELL, EAST_CELL));
        assert!(g.can_step(FROM_CELL, diagonal), "the diagonal itself is level");
        assert!(!g.step_ok(FROM_CELL, diagonal, m, true));
    }

    /// `ColumnOfPoint` (0x00A49440) subtracts the grid's own padding (0x00A49446), not half a cell.
    #[test]
    fn column_of_point_0x00a49440_uses_the_grids_padding() {
        let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
        // (0.6 - 0.25) / 0.5 + 0.5 = 1.2: cell 1; with padding 0.5 it is 0.7: cell 0.
        let p = Vec2::new(EDGE_X, 0.0);
        assert_eq!(g.point_cell(p).1, 1);
        g.padding = WIDE_PADDING;
        assert_eq!(g.point_cell(p).1, 0);
    }

    #[test]
    fn a_diagonal_needs_both_orthogonal_neighbours_accepted() {
        let mut g = make(vec![0u8; 100], 10);
        let m = Mover::default();
        assert!(g.step_ok((5, 5), (6, 6), m, true));
        // A kind 8 orthogonal neighbour (not 7) is not accepted, so the diagonal is dropped as well; so is kind 7.
        g.set_kind(6, 5, 8);
        assert!(!g.step_ok((5, 5), (6, 6), m, true));
        g.set_kind(6, 5, 0);
        g.set_kind(5, 6, 7);
        assert!(!g.step_ok((5, 5), (6, 6), m, true));
    }

    /// 0x00A471E0: a wall cell's middle inside the triangle (clockwise from +Y, as a ring's places run) blocks it; one outside,
    /// or a creature stamp (kind 6) inside, does not. The box's cells are scanned row by row (0x00A47312 a row's columns,
    /// 0x00A47366 the next column, 0x00A4736F the next row).
    #[test]
    fn triangle_clear_looks_for_wall_middles_inside() {
        // The wall of kind 7 across column 5 (x 2.5 to 3.0, middles at x 2.75) from row 2 (y 1.0) up.
        let g = grid();
        let centre = Vec2::new(2.0, 3.0);
        // A wedge east of the centre, reaching x 3.3: it holds the wall's middles at x 2.75.
        let east = [centre, centre + Vec2::new(1.2, 0.6), centre + Vec2::new(1.2, -0.6)];
        assert!(!g.triangle_clear(east));
        // A wedge west of it holds none.
        let west = [centre, centre + Vec2::new(-1.2, -0.6), centre + Vec2::new(-1.2, 0.6)];
        assert!(g.triangle_clear(west));
        // A creature's stamp is no wall.
        let mut g = grid();
        for row in 2..10 {
            g.set_kind(row, 5, 6);
        }
        assert!(g.triangle_clear(east));
    }

    /// IsFree's radius is half the controller's +4 (0x00A62A90): a human's 0.105 m, not half its PersonalSpace. A spot 0.385 m
    /// from a wall cell's middle, as den211's door's use spot is, is free for it: the box does not reach that cell.
    #[test]
    fn is_free_takes_half_the_stamp_radius() {
        let g = grid();
        let human = Mover {
            size: 0.35,
            class: 0,
            budget: None,
        };
        let spot = g.centre(2, 2).xy() + Vec2::new(0.385, 0.0);
        assert!(g.is_free(spot, human.stamp_radius()));
        assert!(!g.is_free(spot, human.size));
    }

    /// `CircleClear` (0x00A46FC0): a grid of no rows, or of no columns, is not clear (0x00A46FF4, 0x00A46FFE), and that is
    /// asked before the box's x is bounded (0x00A47053), so a not-a-number x on such a grid is not clear either.
    #[test]
    fn circle_clear_0x00a46fc0_a_grid_of_no_cells_is_not_clear() {
        let mut g = make(Vec::new(), 0);
        assert!(!g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false));
        assert!(!g.is_free_with(Vec2::new(f32::NAN, 1.0), 0.5, false, false));
        g.columns = 4;
        assert!(!g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false), "rows 0");
        g.columns = 0;
        g.rows = 4;
        assert!(!g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false), "columns 0");
    }

    /// `CircleClear` (0x00A46FC0): a box whose x - r is not below `s_infinityClear` (+infinity), or whose x + r is not above
    /// its negation, is clear without a cell read (0x00A47053, 0x00A47068), not a number included; on a grid all wall.
    #[test]
    fn circle_clear_0x00a46fc0_an_unbounded_x_is_clear() {
        let g = make(vec![8u8; 100], 10);
        assert!(
            !g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false),
            "the wall blocks a bounded box"
        );
        for x in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert!(g.is_free_with(Vec2::new(x, 1.0), 0.5, false, false), "x {x}");
        }
    }

    /// `CircleClear` (0x00A46FC0) tests the cells from `RowOfPoint`/`ColumnOfPoint` of p - r to those of p + r, both ends
    /// included (0x00A4719B, 0x00A471A8): a wall in the box's last column within a cell blocks, the same wall a column
    /// outside the box does not, though it is within a cell of the point.
    #[test]
    fn circle_clear_0x00a46fc0_tests_the_cells_of_the_box_both_ends_included() {
        let mut g = make(vec![0u8; 100], 10);
        // Column 1's middle at x 0.75, 0.45 from the point.
        g.set_kind(0, 1, 8);
        let p = Vec2::new(1.2, 0.25);
        // Box x 1.1..1.3: column 2 alone.
        assert!(g.is_free_with(p, 0.1, false, false));
        // Box x 0.9..1.5: columns 1 to 3, column 1 its low end.
        assert!(!g.is_free_with(p, 0.3, false, false));
    }

    /// `CircleClear` (0x00A46FC0): a cell that is no wall, kinds 0 to 5, kind 6 without the stamps flag, a placeable count
    /// without the counter flag (0x00A470E1-0x00A47108), never blocks, even under the point.
    #[test]
    fn circle_clear_0x00a46fc0_a_cell_that_is_no_wall_does_not_block() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75); // cell (5, 5)'s middle
        for kind in 0..=6 {
            g.set_kind(5, 5, kind);
            assert!(g.is_free_with(p, 0.5, false, false), "kind {kind}");
        }
        g.set_kind(5, 5, 0);
        g.bytes[5 * 10 + 5] |= 0x30;
        assert!(g.is_free_with(p, 0.5, false, false), "a placeable count unasked");
        assert!(
            g.is_free_with(p, 0.5, true, false),
            "a placeable count with the stamps flag alone"
        );
    }

    /// `CircleClear` (0x00A46FC0): kind 7 (0x00A470E7) and 8 and up (0x00A470E3) are walls whatever the flags.
    #[test]
    fn circle_clear_0x00a46fc0_kinds_7_and_up_are_walls_whatever_the_flags() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75);
        for kind in 7..=15 {
            g.set_kind(5, 5, kind);
            for (stamps, counted) in [(false, false), (true, false), (false, true), (true, true)] {
                assert!(
                    !g.is_free_with(p, 0.5, stamps, counted),
                    "kind {kind} {stamps} {counted}"
                );
            }
        }
    }

    /// `CircleClear` (0x00A46FC0): kind 6 is a wall only with the stamps flag (param_4, 0x00A470E9-0x00A470F1); kind 5 is not
    /// with it.
    #[test]
    fn circle_clear_0x00a46fc0_kind_6_is_a_wall_with_the_stamps_flag() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75);
        g.set_kind(5, 5, 6);
        assert!(g.is_free_with(p, 0.5, false, false));
        assert!(!g.is_free_with(p, 0.5, true, false));
        assert!(
            g.is_free_with(p, 0.5, false, true),
            "the counter flag is not the stamps flag"
        );
        g.set_kind(5, 5, 5);
        assert!(g.is_free_with(p, 0.5, true, false));
    }

    /// `CircleClear` (0x00A46FC0): with the counter flag (param_5) a placeable count over 0 (`CellCounter` 0x00A49160, bits 4
    /// and 5; 0x00A47108) is a wall whatever the kind; the counter flag asks `CellCounter` (0x00A47101) alone, so a cell
    /// whose bits 4 and 5 are 0 is open with only its crowding bits, 6 and 7, set.
    #[test]
    fn circle_clear_0x00a46fc0_a_placeable_count_is_a_wall_with_the_counter_flag() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75);
        g.bytes[5 * 10 + 5] = 0xC0 | 1;
        assert!(g.is_free_with(p, 0.5, false, true), "the crowding counter");
        for count in 1..=3u8 {
            g.bytes[5 * 10 + 5] = (count << 4) | 1;
            assert!(!g.is_free_with(p, 0.5, false, true), "count {count}");
            assert!(g.is_free_with(p, 0.5, false, false), "count {count} unasked");
        }
    }

    /// `CircleClear` (0x00A46FC0): a wall whose middle is at most r from the point blocks (`Geometry::PointWithinRadius2D`
    /// 0x004EB010, the squared distance against r * r, equal within; 0x00A47146), however far beyond a cell.
    #[test]
    fn circle_clear_0x00a46fc0_a_wall_within_r_blocks_r_itself_included() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 2, 8); // middle (1.25, 0.25)
        let p = Vec2::new(2.25, 0.25); // 1.0 from it
        assert!(!g.is_free_with(p, 1.0, false, false));
        assert!(g.is_free_with(p, 0.99, false, false));
    }

    /// Fixture: a leg's fine path, start first: V[4] to V[0] of the exe's goal-first vector.
    const LEG: [(i32, i32); 5] = [(0, 0), (0, 1), (1, 2), (2, 2), (2, 3)];

    /// AppendCellPath (0x00A4C630) reads the goal-first vector from its end: the cells go in start first, in walking order.
    #[test]
    fn append_cell_path_0x00a4c630_appends_the_cells_start_first() {
        assert_eq!(append_cell_path(&LEG, 0, false), &LEG[..4]);
    }

    /// Each cell goes in at CellPosition (0x00A49B70, no trace): index times cell plus the grid's padding plus the base,
    /// at the cell's height; not the half-cell middle.
    #[test]
    fn append_cell_path_0x00a4c630_puts_each_cell_at_its_cell_position() {
        let mut g = make(vec![0u8; 100], 10);
        g.padding = WIDE_PADDING;
        g.base = Vec2::new(1.0, 1.0);
        let mut heights = vec![0i16; 100];
        heights[2 * 10 + 3] = 7;
        g.heights = Arc::new(heights);
        g.height_unit = 0.25;
        assert_eq!(g.cell_position(2, 3), Vec3::new(3.0, 2.5, 1.75));
        assert_ne!(g.cell_position(2, 3).xy(), g.centre(2, 3).xy());
        // Off the grid: the base corner.
        assert_eq!(g.cell_position(-1, 3), Vec3::new(1.0, 1.0, 0.0));
    }

    /// RunLeg passes 1 for the first leg (0x00A4D789), after adding the exact start: its start cell is skipped. A later
    /// leg (0 at 0x00A4D7DB) appends its start cell.
    #[test]
    fn append_cell_path_0x00a4c630_skips_the_start_cell_only_on_the_first_leg() {
        assert_eq!(append_cell_path(&LEG, 0, true), &LEG[1..4]);
        assert_eq!(append_cell_path(&LEG, 0, false)[0], LEG[0]);
    }

    /// `i < size - 1 - cut` (0x00A4C693): V[0] to V[cut], the leg's end back to where the commit stops, are not appended.
    #[test]
    fn append_cell_path_0x00a4c630_stops_cut_cells_short_of_the_legs_end() {
        assert_eq!(append_cell_path(&LEG, 2, false), &LEG[..2]);
        assert_eq!(append_cell_path(&LEG, 2, true), &LEG[1..2]);
        assert_eq!(append_cell_path(&LEG, 1, false), &LEG[..3]);
    }

    /// 0x00A4C695: nothing when size - 1 - cut is no more than the flag.
    #[test]
    fn append_cell_path_0x00a4c630_appends_nothing_when_the_cut_leaves_no_more_than_the_skipped_start() {
        assert!(append_cell_path(&LEG, 3, true).is_empty());
        assert!(append_cell_path(&LEG, 4, false).is_empty());
        assert!(append_cell_path(&LEG[..1], 0, false).is_empty());
        assert!(append_cell_path(&[], 0, true).is_empty());
        assert_eq!(append_cell_path(&LEG, 3, false), &LEG[..1]);
    }

    /// `Pathfinding::Grid::CellPosition` (0x00A49B70), as `CircleClear` (0x00A46FC0) takes a wall's middle: the index times
    /// the cell plus the grid's padding (+0x38) plus the base, not half a cell.
    #[test]
    fn cell_position_0x00a49b70_puts_a_cells_middle_at_the_grids_padding() {
        let mut g = make(vec![0u8; 100], 10);
        g.padding = WIDE_PADDING;
        g.base = Vec2::new(1.0, 1.0);
        g.set_kind(0, 0, 8); // middle (1.5, 1.5)
        // 1.0 from (1.5, 1.5); 1.25 from (1.25, 1.25), which half a cell would give.
        let p = Vec2::new(2.5, 1.5);
        assert!(!g.is_free_with(p, 1.0, false, false));
        // 1.0 from (1.25, 1.25), 1.27 from (1.5, 1.5).
        let q = Vec2::new(0.25, 1.25);
        assert!(g.is_free_with(q, 1.0, false, false));
    }

    /// `CircleClear` (0x00A46FC0): a wall beyond r blocks when its middle is less than a cell (+0x30) from the point
    /// (0x00A47192); exactly a cell does not.
    #[test]
    fn circle_clear_0x00a46fc0_a_wall_less_than_a_cell_away_blocks() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 2, 8); // middle (1.25, 0.25)
        assert!(!g.is_free_with(Vec2::new(1.74, 0.25), 0.3, false, false));
        assert!(g.is_free_with(Vec2::new(1.75, 0.25), 0.3, false, false));
    }

    /// `CircleClear` (0x00A46FC0): when no wall in the box blocks, the answer is clear (0x00A471AE), walls a cell or more
    /// away and beyond r included.
    #[test]
    fn circle_clear_0x00a46fc0_is_clear_when_no_wall_blocks() {
        let mut g = make(vec![0u8; 100], 10);
        for (row, column) in [(4, 4), (4, 6), (6, 4), (6, 6)] {
            g.set_kind(row, column, 8);
        }
        // Cell (5, 5)'s middle: each wall's middle 0.71 away, r 0.6 boxes them all.
        assert!(g.is_free_with(Vec2::new(2.75, 2.75), 0.6, false, false));
        assert!(make(vec![0u8; 100], 10).is_free_with(Vec2::new(2.75, 2.75), 0.6, true, true));
    }

    /// `CircleClear` (0x00A46FC0) measures in x and y alone (0x00A4716C, 0x004EB044 the z term 0 * 0): a wall's cell height
    /// does not move its middle away.
    #[test]
    fn circle_clear_0x00a46fc0_ignores_the_cells_height() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(5, 5, 8);
        g.heights = Arc::new(vec![1000; 100]);
        g.height_unit = 1.0;
        assert!(!g.is_free_with(Vec2::new(2.75, 2.75), 0.1, false, false));
        assert!(
            !g.is_free_with(Vec2::new(3.2, 2.75), 0.3, false, false),
            "0.45 away in the plane"
        );
    }

    /// `CircleClear` (0x00A46FC0): a box cell off the grid is kind 9 (`CellKind` 0x00A49070), a wall, and its middle is the
    /// grid's base corner (`CellPosition` 0x00A49B70 returns early, 0x00A49B90-0x00A49BA3): it blocks only when that corner
    /// is within r or a cell of the point.
    #[test]
    fn circle_clear_0x00a46fc0_an_off_grid_cell_is_a_wall_at_the_base_corner() {
        let g = make(vec![0u8; 1], 1);
        assert_eq!(g.kind(0, 1), OFF_GRID);
        // Box x 0.15..0.75: columns 0 and 1, column 1 off the grid; (0, 0) 0.46 away.
        assert!(!g.is_free_with(Vec2::new(0.45, 0.1), 0.3, false, false));
        // Box x 0.3..0.9: the same columns; (0, 0) 0.61 away.
        assert!(g.is_free_with(Vec2::new(0.6, 0.1), 0.3, false, false));
    }

    /// CircleClear (0x00A46FC0) and TriangleClear (0x00A471E0) answer for a grid of no cells as for an area with none: not
    /// clear (0x00A46FF4, 0x00A46FFE, 0x00A47222, 0x00A4722C), so a melee ring there has every open place near-only; a box
    /// whose x is not a number is clear (0x00A47053, 0x00A47068, 0x00A47297, 0x00A472AC): for TriangleClear a not-a-number
    /// x in the third point, the last `MINPS`/`MAXPS` operand (0x00A4725E, 0x00A47286).
    #[test]
    fn an_empty_grid_is_not_clear_and_an_unbounded_box_is() {
        let empty = make(Vec::new(), 0);
        assert!(!empty.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false));
        assert!(!empty.triangle_clear([Vec2::ZERO, Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0)]));
        let g = make(vec![8u8; 100], 10);
        assert!(g.is_free_with(Vec2::new(f32::NAN, 1.0), 0.5, false, false));
        assert!(g.triangle_clear([Vec2::ZERO, Vec2::new(0.0, 1.0), Vec2::new(f32::NAN, 0.0)]));
    }

    /// Fixture: a triangle wound as a ring's places are (centre, vertex, next vertex clockwise from +Y) holding cell (0, 0)'s
    /// middle (0.25, 0.25) on the test grids.
    const CLOCKWISE: [Vec2; 3] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)];

    /// `TriangleClear` (0x00A471E0): a grid of no rows, or of no columns, is not clear (0x00A47222, 0x00A4722C), asked before
    /// the box is bounded, so a not-a-number triangle there is not clear either.
    #[test]
    fn triangle_clear_0x00a471e0_a_grid_of_no_cells_is_not_clear() {
        let mut g = make(Vec::new(), 0);
        assert!(!g.triangle_clear(CLOCKWISE));
        assert!(!g.triangle_clear([Vec2::new(f32::NAN, f32::NAN); 3]));
        g.columns = 4;
        assert!(!g.triangle_clear(CLOCKWISE), "rows 0");
        g.columns = 0;
        g.rows = 4;
        assert!(!g.triangle_clear(CLOCKWISE), "columns 0");
    }

    /// `TriangleClear` (0x00A471E0): a box whose low x is not below `s_infinityClear` (+infinity), or whose high x is not
    /// above its negation, is clear without a cell read (0x00A47297, 0x00A472AC); on a grid all wall.
    #[test]
    fn triangle_clear_0x00a471e0_an_unbounded_x_is_clear() {
        let g = make(vec![8u8; 100], 10);
        assert!(!g.triangle_clear(CLOCKWISE));
        for x in [f32::INFINITY, f32::NEG_INFINITY] {
            let t = [Vec2::new(x, 0.0), Vec2::new(x, 1.0), Vec2::new(x, 2.0)];
            assert!(g.triangle_clear(t), "x {x}");
        }
    }

    /// `TriangleClear` (0x00A471E0) builds its box by `MINPS` and `MAXPS` of the first point with the second, then with the
    /// third (0x00A47257-0x00A47286), each answering its second operand where either is not a number: a not-a-number x in
    /// the third point makes the box's x one, and the triangle clear; in the first or second it drops out of the box and the
    /// cells are read (the wall's middle passes the tests that read that x, `PointInTriangle` 0x004EB070).
    #[test]
    fn triangle_clear_0x00a471e0_a_not_a_number_x_counts_only_in_the_third_point() {
        let g = make(vec![8u8; 100], 10);
        let [a, b, c] = CLOCKWISE;
        assert!(g.triangle_clear([a, b, Vec2::new(f32::NAN, c.y)]));
        assert!(!g.triangle_clear([Vec2::new(f32::NAN, a.y), b, c]));
        assert!(!g.triangle_clear([a, Vec2::new(f32::NAN, b.y), c]));
    }

    /// `TriangleClear` (0x00A471E0) reads the cells from `RowOfPoint`/`ColumnOfPoint` of the box's low corner to those of its
    /// high corner, both ends included (0x00A47366, 0x00A4736F): a wall whose middle is a vertex at either end blocks.
    #[test]
    fn triangle_clear_0x00a471e0_reads_the_cells_of_the_box_both_ends_included() {
        // Vertices on the middles of cells (0, 0), (2, 0) and (0, 2).
        let t = [Vec2::new(0.25, 0.25), Vec2::new(0.25, 1.25), Vec2::new(1.25, 0.25)];
        for (row, column) in [(0, 0), (2, 0), (0, 2)] {
            let mut g = make(vec![0u8; 100], 10);
            g.set_kind(row, column, 8);
            assert!(!g.triangle_clear(t), "({row}, {column})");
        }
    }

    /// `TriangleClear` (0x00A471E0): kinds 7 (0x00A47323) and 8 and up (0x00A4731F) alone are walls; the cell's one test is
    /// `CellKind` (0x00A47318), so kinds 0 to 6 are open whatever the counters' bits.
    #[test]
    fn triangle_clear_0x00a471e0_kinds_7_and_up_alone_are_walls() {
        let mut g = make(vec![0u8; 100], 10);
        for kind in 0..=6 {
            g.set_kind(0, 0, kind);
            assert!(g.triangle_clear(CLOCKWISE), "kind {kind}");
        }
        g.bytes[0] = 0xF0 | 1;
        assert!(g.triangle_clear(CLOCKWISE), "both counters full");
        for kind in 7..=15 {
            g.set_kind(0, 0, kind);
            assert!(!g.triangle_clear(CLOCKWISE), "kind {kind}");
        }
    }

    /// `TriangleClear` (0x00A471E0): a wall blocks when its middle is in the triangle by `Geometry::PointInTriangle`
    /// (0x004EB070, 0x00A4735D), a middle on an edge inside; just past the edge it does not.
    #[test]
    fn triangle_clear_0x00a471e0_a_wall_middle_on_an_edge_is_inside() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 0, 8); // middle (0.25, 0.25)
        assert!(!g.triangle_clear([Vec2::new(0.25, 0.0), Vec2::new(0.25, 1.0), Vec2::new(1.0, 0.0)]));
        assert!(g.triangle_clear([Vec2::new(0.3, 0.0), Vec2::new(0.3, 1.0), Vec2::new(1.0, 0.0)]));
    }

    /// `TriangleClear` (0x00A471E0) takes a wall's middle as `CellPosition` (0x00A49B70) gives it: the index times the cell
    /// plus the grid's padding (+0x38) plus the base, not half a cell.
    #[test]
    fn triangle_clear_0x00a471e0_reads_the_middle_at_the_grids_padding() {
        let mut g = make(vec![0u8; 100], 10);
        g.padding = WIDE_PADDING;
        g.set_kind(0, 0, 8); // middle (0.5, 0.5); half a cell would put it at (0.25, 0.25)
        let t = [Vec2::new(0.4, 0.4), Vec2::new(0.4, 0.7), Vec2::new(0.7, 0.4)];
        assert!(!g.triangle_clear(t));
        let t = [Vec2::new(0.1, 0.1), Vec2::new(0.1, 0.4), Vec2::new(0.4, 0.1)];
        assert!(g.triangle_clear(t));
    }

    /// `TriangleClear` (0x00A471E0): `PointInTriangle` (0x004EB070) holds points for one winding alone, every cross product at
    /// least 0 (0x004EB0A3, 0x004EB0D1, 0x004EB0F4): the triangle wound the other way holds no wall's middle, on a grid all wall.
    #[test]
    fn triangle_clear_0x00a471e0_holds_walls_in_one_winding_alone() {
        let g = make(vec![8u8; 100], 10);
        let [a, b, c] = CLOCKWISE;
        assert!(!g.triangle_clear([a, b, c]));
        assert!(g.triangle_clear([a, c, b]));
    }

    /// `TriangleClear` (0x00A471E0) through `PointInTriangle` (0x004EB070): a cross product that is not a number passes its
    /// test (0x004EB0A3 `TEST AH, 0x41`, 0x004EB0D1 and 0x004EB0F4 `JNP`), only one below 0 fails. A third point whose y is
    /// not a number (the box's rows then read as row 0, 0x00A472CB) leaves the first edge's test alone to decide.
    #[test]
    fn triangle_clear_0x00a471e0_a_not_a_number_cross_product_is_inside() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 0, 8); // middle (0.25, 0.25)
        // First edge up x 0: the middle is right of it.
        assert!(!g.triangle_clear([Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, f32::NAN)]));
        // First edge up x 1: the middle is left of it, the box still reaching x 0.
        assert!(g.triangle_clear([Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, f32::NAN)]));
    }

    /// `TriangleClear` (0x00A471E0): a box cell off the grid is kind 9 (`CellKind` 0x00A49070), a wall, its middle the grid's
    /// base corner (`CellPosition` 0x00A49B70 returns early): it blocks only when that corner is in the triangle.
    #[test]
    fn triangle_clear_0x00a471e0_an_off_grid_cell_is_a_wall_at_the_base_corner() {
        let g = make(vec![0u8; 1], 1);
        assert_eq!(g.kind(0, 1), OFF_GRID);
        // Box x to 1.0: columns 0 to 2, 1 and 2 off the grid; (0, 0) inside.
        assert!(!g.triangle_clear([Vec2::new(-0.1, -0.1), Vec2::new(-0.1, 1.0), Vec2::new(1.0, -0.1)]));
        // The same columns, (0, 0) outside.
        assert!(g.triangle_clear([Vec2::new(0.1, 0.1), Vec2::new(0.1, 1.0), Vec2::new(1.0, 0.1)]));
    }

    /// `TriangleClear` (0x00A471E0): when no wall's middle in the box is in the triangle, it is clear (0x00A47371), a wall
    /// within the box but outside the triangle included.
    #[test]
    fn triangle_clear_0x00a471e0_is_clear_when_no_wall_middle_is_inside() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(2, 2, 8); // middle (1.25, 1.25), past the hypotenuse
        let t = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.5), Vec2::new(1.5, 0.0)];
        assert!(g.triangle_clear(t));
        g.set_kind(1, 1, 8); // middle (0.75, 0.75), inside
        assert!(!g.triangle_clear(t));
    }

    /// CircleClear's high corner is taken as `RowOfPoint` and `ColumnOfPoint` give it, a negative index as 0 (0x00A470C2): a
    /// box ending just below the grid's base still tests the first row and column, and a wall there within a cell of the
    /// point blocks it (0x00A47192).
    #[test]
    fn a_box_just_below_the_base_tests_the_first_cell() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 0, 8);
        // The box's top at y -0.05, below the base; the wall's middle (0.25, 0.25) 0.4 m away, within a cell.
        assert!(!g.is_free_with(Vec2::new(0.25, -0.15), 0.1, false, false));
        assert!(
            g.is_free_with(Vec2::new(0.25, -3.0), 0.1, false, false),
            "far off, the wall's middle is beyond a cell"
        );
    }

    /// ISLOCATIONSAFE answers true far off the walk grid (0x0065AF40 over `IsLocationSafe` 0x0073DE70, whose first test is
    /// `Grid::CircleClear` 0x00A46FC0), as vanilla did at (1000, 1000, 0) and (-500, 143, -14) in the running game (#440). An
    /// off-grid cell reads kind 9, blocked (`CellKind` 0x00A49070), but its middle is the grid's base corner
    /// (`CellPosition` 0x00A49B70), which a far point never has within its radius or a cell. The `infinityClear` shortcut
    /// (0x00A47053) is +infinity (0x00AD48A6 stores 0x7F800000), so it is no shortcut for a finite point. The earlier reading
    /// that an off-grid cell blocks (DAOLib dev/PATHFINDING.md, 2026-11-01) was wrong.
    #[test]
    fn a_location_far_off_the_grid_is_safe_and_its_cells_are_read_at_the_base() {
        let g = make(vec![9u8; 100], 10);
        let probe = crate::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        // The whole grid is wall: a point on it is unsafe, a point off it is not.
        assert!(!g.is_location_safe_in(None, Vec3::new(2.0, 2.0, 0.0), &probe));
        for at in [
            [1000.0, 1000.0, 0.0],
            [-500.0, 143.0, -14.0],
            [3.0, 1000.0, 0.0],
            [-500.0, 2.0, 0.0],
        ] {
            assert!(g.is_location_safe_in(None, Vec3::from_array(at), &probe), "{at:?}");
        }
    }

    /// A scene whose footprint ray answers `clear`, noting each point and probe size it is cast at.
    struct Rays {
        clear: bool,
        cast: std::cell::RefCell<Vec<(Vec3, f32)>>,
    }

    impl Rays {
        fn new(clear: bool) -> Self {
            Rays {
                clear,
                cast: Default::default(),
            }
        }
    }

    impl Scene for Rays {
        fn ground_height(&self, at: Vec3) -> f32 {
            at.z
        }
        fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32) -> bool {
            true
        }
        fn location_ray_clear(&self, probe: &crate::world::placement::SafeProbe, at: Vec3) -> bool {
            self.cast.borrow_mut().push((at, probe.half));
            self.clear
        }
    }

    /// Fixture: a probe's radius, the path's +4.
    const SAFE_HALF: f32 = 4.0;
    /// Fixture: the wall cell of the safety tests, the middle of a 20 by 20 grid.
    const SAFE_WALL: (i32, i32) = (10, 10);

    /// A 20 by 20 grid with one wall cell at [`SAFE_WALL`], and that cell's middle.
    fn walled_once() -> (WalkGrid, Vec2) {
        let mut g = make(vec![0u8; 400], 20);
        g.set_kind(SAFE_WALL.0, SAFE_WALL.1, 8);
        let wall = g.cell_position(SAFE_WALL.0, SAFE_WALL.1).xy();
        (g, wall)
    }

    /// `CCArea::IsLocationSafe` 0x0073DE70: a point IsFree refuses (0x0073DE94) answers 0 at 0x0073DE9B, and no ray is cast;
    /// a free one casts its one ray at the point as given (0x0073DF06).
    #[test]
    fn is_location_safe_0x0073de70_casts_nothing_where_is_free_fails() {
        let (g, wall) = walled_once();
        let probe = crate::world::placement::SafeProbe {
            half: SAFE_HALF,
            ..Default::default()
        };
        let rays = Rays::new(true);
        assert!(!g.is_location_safe_in(Some(&rays), wall.extend(0.0), &probe));
        assert!(rays.cast.borrow().is_empty(), "IsFree failed: nothing cast");
        let free = Vec2::new(1.0, 1.0).extend(2.0);
        assert!(g.is_location_safe_in(Some(&rays), free, &probe));
        assert_eq!(
            *rays.cast.borrow(),
            [(free, SAFE_HALF)],
            "one ray, at the point, of the path's radius"
        );
    }

    /// 0x0073DF0D: a free point whose footprint ray is blocked answers 0.
    #[test]
    fn is_location_safe_0x0073de70_a_blocked_ray_answers_0() {
        let (g, _) = walled_once();
        let probe = crate::world::placement::SafeProbe {
            half: SAFE_HALF,
            ..Default::default()
        };
        let at = Vec3::new(1.0, 1.0, 0.0);
        assert!(!g.is_location_safe_in(Some(&Rays::new(false)), at, &probe));
        assert!(g.is_location_safe_in(Some(&Rays::new(true)), at, &probe));
    }

    /// 0x00A62A90 (called at 0x0073DE94) halves the path's radius (0x00AE70F8) for IsFree, while the ray takes it whole: a
    /// wall cell whose middle is within the half radius of the point fails it, and one past the half but within the whole
    /// radius does not.
    #[test]
    fn is_location_safe_0x0073de70_tests_is_free_at_half_the_radius() {
        let (g, wall) = walled_once();
        let probe = crate::world::placement::SafeProbe {
            half: SAFE_HALF,
            ..Default::default()
        };
        let within_half = wall + Vec2::new(0.75 * SAFE_HALF / 2.0, 0.0);
        let past_half = wall + Vec2::new(0.75 * SAFE_HALF, 0.0);
        assert!(!g.is_location_safe_in(None, within_half.extend(0.0), &probe));
        assert!(g.is_location_safe_in(None, past_half.extend(0.0), &probe));
    }

    /// 0x0073DF13: with creatureCheck 0 (no discs in the probe, as ISLOCATIONSAFE, CanMoveTo, FanSearch and NearestFree ask
    /// it) a free point with a clear ray answers 1 (0x0073DF4B).
    #[test]
    fn is_location_safe_0x0073de70_without_creature_check_answers_1_on_a_clear_ray() {
        let (g, _) = walled_once();
        let probe = crate::world::placement::SafeProbe {
            half: SAFE_HALF,
            ..Default::default()
        };
        let at = Vec3::new(1.0, 1.0, 0.0);
        assert!(g.is_location_safe_in(Some(&Rays::new(true)), at, &probe));
        assert!(g.is_location_safe_in(None, at, &probe));
    }

    /// 0x0073DF15..0x0073DF49: with creatureCheck set, the xy segment (x - s, y - s) to (x + s, y + s) is tested against the
    /// creatures' discs (`IsSegmentClearOfCreatures` 0x0073D780): a disc on it answers 0, one well off it does not.
    #[test]
    fn is_location_safe_0x0073de70_with_creature_check_tests_the_discs() {
        let (g, _) = walled_once();
        let at = Vec2::new(1.0, 1.0);
        let probe = |centre: Vec2| crate::world::placement::SafeProbe {
            half: 0.5,
            discs: vec![crate::world::placement::Disc {
                id: 1,
                centre,
                radius: 0.1,
            }],
            ..Default::default()
        };
        assert!(
            !g.is_location_safe_in(None, at.extend(0.0), &probe(at)),
            "a disc on the point"
        );
        assert!(
            !g.is_location_safe_in(None, at.extend(0.0), &probe(at + Vec2::new(0.4, 0.4))),
            "a disc on the segment's far end"
        );
        assert!(
            g.is_location_safe_in(None, at.extend(0.0), &probe(at + Vec2::new(3.0, -3.0))),
            "a disc well off it"
        );
    }

    #[test]
    fn a_blocked_goal_takes_the_nearest_free_ground_back_toward_the_start() {
        let g = grid();
        let m = Mover::default();
        let blocked = g.centre(2, 2).xy();
        let start = g.centre(8, 2).xy();
        let route = g
            .find_route(start, blocked, m)
            .expect("a route to the blocked goal's neighbour");
        let end = route.points.last().unwrap().xy();
        assert!(g.is_free(end, m.stamp_radius()));
        assert!(end.distance(blocked) <= GOAL_REACH);
        assert!(end.y > blocked.y, "back toward the start (larger y)");
        assert!(route.moved_start.is_none());
        // Nothing free within 2 m: the goal is kept as it is (and, a kind 8 cell, nothing reaches it: each leg's path ends
        // at the nearest cell that can be reached, the corner (2, 2) of the open patch toward it). RunLeg (0x00A4D1F0)
        // adds no point for a leg's end short of the goal, and AppendCellPath (0x00A4C630) never appends the end cell, so
        // the first leg adds the exact start alone and the second, from the start again, the start's cell: the path ends
        // there, one cell before the corner.
        let mut walled = make(vec![8u8; 6400], 80);
        for r in 0..3 {
            for c in 0..3 {
                walled.set_kind(r, c, 1);
            }
        }
        let goal = walled.centre(40, 40).xy();
        assert_eq!(walled.nearest_free(goal, Vec2::X, GOAL_REACH, m), None);
        let route = walled
            .find_route(walled.centre(1, 1).xy(), goal, m)
            .expect("as near as it goes");
        assert_eq!(walled.cell_of(route.points.last().unwrap().xy()), (1, 1));
    }

    #[test]
    fn a_blocked_start_is_moved_only_by_a_nearest_free_hit() {
        let g = grid();
        let m = Mover::default();
        let open = g.centre(8, 1).xy();
        let blocked = g.centre(2, 2).xy();
        // A fan search's hit changes the path's start and does not move the creature.
        let route = g.find_route(blocked, open, m).expect("a route from the blocked cell");
        assert!(fan_search(&g, blocked, open - blocked, START_REACH, m, &mut Randoms::default()).is_some());
        assert!(route.moved_start.is_none());
        assert!(g.is_free(route.points[0].xy(), m.stamp_radius()));
        // NearestFree itself finds free ground toward the goal, which a caller moves a creature to.
        let near = g
            .nearest_free(blocked, open - blocked, START_REACH, m)
            .expect("ground within 5 m");
        assert!(g.is_free(near, m.stamp_radius()) && near.distance(blocked) <= START_REACH);
        // A free start is never moved.
        assert!(
            g.find_route(open, g.centre(8, 8).xy(), m)
                .is_some_and(|r| r.moved_start.is_none())
        );
        // Neither search finding anything (a field of 9s but for the start's own pocket), the start
        // stays and the search from it finds no way: no route, and nothing moved.
        let mut lost = make(vec![9u8; 1600], 40);
        lost.set_kind(20, 20, 1);
        let at = lost.centre(20, 20).xy();
        assert_eq!(
            fan_search(&lost, at, Vec2::X, START_REACH, m, &mut Randoms::default()),
            None
        );
        // The search finds nothing from a cell of 9: each leg's path is the start's cell alone, which is not empty, so
        // RunLeg (0x00A4D1F0) counts two failures and gives up. The first leg adds the exact start (0x00A4D764);
        // AppendCellPath has no cell to add on either leg, and an end short of the goal adds no point: a path of one point.
        assert!(lost.search(lost.cell_of(at), (20, 30), m).is_none());
        assert!(
            lost.find_route(at, lost.centre(20, 30).xy(), m)
                .is_some_and(|r| r.moved_start.is_none() && r.points.len() == 1 && r.points[0].xy() == at)
        );
    }

    #[test]
    fn the_path_goes_round_the_wall_and_over_a_stamp_at_a_cost() {
        let mut g = grid();
        // Around the wall, through row 0 or 1 (a wall of 7 would be crossed at +8, a shut door: answer 6).
        for r in 2..10 {
            g.set_kind(r, 5, 8);
        }
        let path = g
            .find_path(g.centre(8, 1).xy(), g.centre(8, 8).xy(), None, &mut Randoms::default())
            .expect("round the wall");
        assert!(path.len() > 2);
        // A kind 7 cell is stepped onto only at a cost, a kind 8 not at all: a one-cell gap of 7 in a
        // wall of 8 is crossed (a shut door), a wall of 8 is not: each leg's path ends at the wall's foot (column 4), and
        // the walk one cell before it (column 3), as AppendCellPath (0x00A4C630) never appends a leg's end cell and
        // RunLeg (0x00A4D1F0) adds no point for an end short of the goal.
        let mut door = make(vec![0u8; 100], 10);
        for r in 0..10 {
            door.set_kind(r, 5, 8);
        }
        let (a, b) = (door.centre(5, 1).xy(), door.centre(5, 8).xy());
        assert!(door.search((5, 1), (5, 8), Mover::default()).is_none());
        let foot = door
            .find_path(a, b, None, &mut Randoms::default())
            .expect("as near as it goes");
        assert_eq!(door.cell_of(foot.last().unwrap().xy()).1, 3);
        door.set_kind(5, 5, 7);
        let cells = door.search((5, 1), (5, 8), Mover::default()).expect("through the door");
        assert!(cells.contains(&(5, 5)));
        // RequestPath answers 6 for it: the barred cell, no path (and a click's walk goes nowhere).
        let route = door.find_route(a, b, Mover::default()).expect("an answer");
        assert!(route.points.is_empty());
        assert_eq!(route.barred.map(|p| door.cell_of(p)), Some((5, 5)));
        // With no coarse level the fine search is the only leg, on the first call: the 6 is answered at once.
        assert_eq!(route.call, 1);
        // And a path round the wall there is walked on the first call too (the legs start in the setup's own call, its
        // answer 7), as a straight walk is (0x00A4BB80's answer 1, before the driver steps).
        let mut round = door.clone();
        round.set_kind(5, 5, 8);
        round.set_kind(0, 5, 1);
        let around = round.find_route(a, b, Mover::default()).expect("an answer");
        assert!(
            around.barred.is_none() && around.points.len() > 2,
            "{:?}",
            around.points
        );
        assert_eq!(around.call, 1);
        let mut clear = make(vec![0u8; 100], 10);
        clear.set_kind(9, 9, 8);
        assert_eq!(
            clear.find_route(a, b, Mover::default()).expect("a straight walk").call,
            1
        );
        assert!(door.find_path(a, b, None, &mut Randoms::default()).is_none());
        // A kind 9 start cannot be stepped from, and none is stepped onto.
        assert!(door.search((5, 1), (5, 5), Mover::default()).is_some());
        let mut pit = make(vec![0u8; 100], 10);
        pit.set_kind(5, 5, 9);
        assert!(pit.search((5, 5), (5, 8), Mover::default()).is_none());
        assert!(pit.search((5, 8), (5, 5), Mover::default()).is_none());
    }

    /// `LookAheadApproach` (0x00A62C90): the world's timer restarted at the call reads the seconds since on the grid's clock.
    #[test]
    fn the_look_aheads_timer_reads_the_clock_from_its_restart() {
        let now = Arc::new(std::sync::Mutex::new(5.0_f64));
        let read = now.clone();
        let g = make(vec![0u8; 4], 2).with_clock(Clock::new(move || *read.lock().expect("the clock")));
        let timer = g.restarted_timer();
        assert_eq!(timer(), 0.0);
        *now.lock().expect("the clock") = 5.25;
        assert_eq!(timer(), 0.25);
    }

    /// A row of five 5-cell blocks over a 25 by 25 grid, each with one region whose entrance is the middle of its edge
    /// toward the next (the coarse level of the engine's file in the small): a coarse route runs through the blocks'
    /// entrances in order. Entrance cells are (row 2, column 7), (2, 12) and (2, 17) for the middle three; the end blocks'
    /// are the start's and the goal's own cells.
    pub(crate) fn row_of_blocks() -> WalkGrid {
        let mut g = make(vec![0u8; 625], 25);
        let cells = [(2, 2), (2, 7), (2, 12), (2, 17), (2, 22)];
        let blocks: Vec<Vec<Entrance>> = (0..25u32)
            .map(|b| {
                let (row, column): (i32, i32) = if b < 5 {
                    cells[b as usize]
                } else {
                    (2 + 5 * (b as i32 / 5), 2 + 5 * (b as i32 % 5))
                };
                let edges = if b < 5 {
                    [b.checked_sub(1), (b < 4).then_some(b + 1)]
                        .into_iter()
                        .flatten()
                        .map(|n| (n, 0u8))
                        .collect()
                } else {
                    Vec::new()
                };
                vec![Entrance {
                    column,
                    row,
                    edges,
                    parent: -1,
                }]
            })
            .collect();
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 5,
            columns: 5,
            rows: 5,
            blocks,
        }]);
        g
    }

    #[test]
    fn the_coarse_route_is_the_blocks_in_a_row_and_a_stretch_runs_between_each_two() {
        let g = row_of_blocks();
        let Coarse::Route(nodes) = g.coarse_route((2, 1), (2, 23)) else {
            panic!("a route");
        };
        // The start's and the goal's own cells for the ends, the entrances between.
        assert_eq!(nodes, vec![(2, 1), (2, 7), (2, 12), (2, 17), (2, 23)]);
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none());
        assert_eq!(found.cells.last(), Some(&(2, 23)));
    }

    /// A 15 by 15 open grid, its first level 3 by 3 blocks of 5 cells: block 0's one entrance has an edge to block 1's
    /// entrance `through`, which has an edge to block 2's one entrance; block 1's entrances sit at `middle`, in order.
    /// The other blocks have none.
    fn three_blocks(middle: &[(i32, i32)], through: u8) -> WalkGrid {
        let mut g = make(vec![0u8; 225], 15);
        let entrance = |(row, column): (i32, i32), edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
        };
        let mut blocks: Vec<Vec<Entrance>> = vec![Vec::new(); 9];
        blocks[0] = vec![entrance((2, 4), vec![(1, through)])];
        blocks[1] = middle
            .iter()
            .enumerate()
            .map(|(k, &cell)| {
                let edges = if k == usize::from(through) {
                    vec![(0, 0), (2, 0)]
                } else {
                    Vec::new()
                };
                entrance(cell, edges)
            })
            .collect();
        blocks[2] = vec![entrance((2, 10), vec![(1, through)])];
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 5,
            columns: 3,
            rows: 3,
            blocks,
        }]);
        g
    }

    /// `EntranceCell` (0x00A49E30, 0x00A49E9F-0x00A49ED4): a node between the ends stands at its entrance's own cell in
    /// the grid, the row from block / columns and the column from block % columns. Swapped, (6, 3) would be in another
    /// block.
    #[test]
    fn entrance_cell_0x00a49e30_is_the_entrances_cell_row_and_column() {
        let g = three_blocks(&[(3, 6)], 0);
        let Coarse::Route(cells) = g.coarse_route((2, 1), (2, 13)) else {
            panic!("a route through the three blocks");
        };
        assert_eq!(cells, vec![(2, 1), (3, 6), (2, 13)]);
    }

    /// 0x00A49E85: the entrance index picks the block's entrance whose cell is answered: through entrance 1 of a block
    /// of two the node stands at entrance 1's cell, not entrance 0's.
    #[test]
    fn entrance_cell_0x00a49e30_the_entrance_index_picks_the_cell() {
        let g = three_blocks(&[(1, 5), (3, 8)], 1);
        let Coarse::Route(cells) = g.coarse_route((2, 1), (2, 13)) else {
            panic!("a route through the three blocks");
        };
        assert_eq!(cells, vec![(2, 1), (3, 8), (2, 13)]);
        let g = three_blocks(&[(1, 5), (3, 8)], 0);
        let Coarse::Route(cells) = g.coarse_route((2, 1), (2, 13)) else {
            panic!("a route through the three blocks");
        };
        assert_eq!(cells, vec![(2, 1), (1, 5), (2, 13)]);
    }

    /// `OverrideEntrancePlace` (0x00A4A8A6-0x00A4A8C6), read back by `EntranceCell` (0x00A49E9F-0x00A49ED4): a cell in
    /// the entrance's block is its place exactly, whatever block of the level it is.
    #[test]
    fn override_entrance_place_0x00a4a840_a_cell_in_its_block_is_its_place() {
        let g = three_blocks(&[(3, 6)], 0);
        assert_eq!(g.override_entrance_place(0, (0, 0)), Some((0, 0)));
        assert_eq!(g.override_entrance_place(1, (3, 7)), Some((3, 7)));
        assert_eq!(g.override_entrance_place(4, (7, 8)), Some((7, 8)));
        assert_eq!(g.override_entrance_place(8, (14, 14)), Some((14, 14)));
    }

    /// 0x00A4A8AD and 0x00A4A8BA take the row and the column mod the side; the place is rebuilt on the given block's
    /// corner, so a cell off the block lands where its remainders fall in it.
    #[test]
    fn override_entrance_place_0x00a4a840_a_cell_off_its_block_lands_in_it() {
        let g = three_blocks(&[(3, 6)], 0);
        assert_eq!(g.override_entrance_place(1, (12, 2)), Some((2, 7)));
        assert_eq!(g.override_entrance_place(4, (1, 1)), Some((6, 6)));
        assert_eq!(g.override_entrance_place(0, (9, 13)), Some((4, 3)));
    }

    /// 0x00A4A8B1 (`IMUL byte`), 0x00A4A8C1 (`ADD CL, DL`) and the byte store at 0x00A4A8C6: the place is a byte, so
    /// on blocks over 16 cells a side the sum wraps: (15, 3) in a block of 20 is 303, the byte 47, read back as row 2,
    /// column 7.
    #[test]
    fn override_entrance_place_0x00a4a840_the_place_is_a_byte() {
        let mut g = make(vec![0u8; 400], 20);
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 20,
            columns: 1,
            rows: 1,
            blocks: vec![Vec::new()],
        }]);
        assert_eq!(g.override_entrance_place(0, (15, 3)), Some((2, 7)));
        assert_eq!(g.override_entrance_place(0, (12, 15)), Some((12, 15)));
    }

    /// A 15 by 15 open grid, its first level 3 by 3 blocks of 5 cells: block 0's one entrance at (2, 4) and block 2's
    /// at (2, 10) each have an edge to both of block 1's entrances, `upper` and `lower`, which have edges to both.
    fn two_ways(upper: (i32, i32), lower: (i32, i32)) -> WalkGrid {
        let mut g = make(vec![0u8; 225], 15);
        let entrance = |(row, column): (i32, i32), edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
        };
        let mut blocks: Vec<Vec<Entrance>> = vec![Vec::new(); 9];
        blocks[0] = vec![entrance((2, 4), vec![(1, 0), (1, 1)])];
        blocks[1] = vec![
            entrance(upper, vec![(0, 0), (2, 0)]),
            entrance(lower, vec![(0, 0), (2, 0)]),
        ];
        blocks[2] = vec![entrance((2, 10), vec![(1, 0), (1, 1)])];
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 5,
            columns: 3,
            rows: 3,
            blocks,
        }]);
        g
    }

    /// Setup (0x00A4D8E0) overwrites both ends' places with their cells (0x00A4A840) before the first level's search:
    /// from their entrances' own cells, (2, 4) and (2, 10), both ways through block 1 cost the same; from the cells,
    /// the start's or the goal's nearness to one way picks it.
    #[test]
    fn override_entrance_place_0x00a4a840_setup_searches_from_the_ends_cells() {
        let g = two_ways((0, 5), (4, 5));
        let middle = |start, goal| match g.coarse_route(start, goal) {
            Coarse::Route(cells) => cells[1],
            _ => panic!("a route through the three blocks"),
        };
        assert_eq!(middle((0, 1), (2, 13)), (0, 5));
        assert_eq!(middle((4, 1), (2, 13)), (4, 5));
        assert_eq!(middle((2, 1), (0, 13)), (0, 5));
        assert_eq!(middle((2, 1), (4, 13)), (4, 5));
    }

    /// 0x00A4A85D-0x00A4A867: only the ends' entrances are overwritten; the nodes between stand at their own cells, so
    /// moving block 1's lower entrance onto the straight line between the ends turns the route to it.
    #[test]
    fn override_entrance_place_0x00a4a840_the_nodes_between_keep_their_own_cells() {
        assert_eq!(
            match two_ways((0, 5), (4, 5)).coarse_route((1, 1), (2, 13)) {
                Coarse::Route(cells) => cells[1],
                _ => panic!("a route"),
            },
            (0, 5)
        );
        assert_eq!(
            match two_ways((0, 5), (2, 5)).coarse_route((1, 1), (2, 13)) {
                Coarse::Route(cells) => cells[1],
                _ => panic!("a route"),
            },
            (2, 5)
        );
    }

    /// 0x00A4A8CC records the old byte and `RestoreEntrancePlaces` (0x00A4A260) puts it back after the search
    /// (0x00A4DCD7): the override lasts for the search alone. The levels are what they were once a route is planned,
    /// and the same route comes out again.
    #[test]
    fn override_entrance_place_0x00a4a840_the_places_are_back_after_the_search() {
        let g = two_ways((0, 5), (4, 5));
        let before = format!("{:?}", g.levels);
        let route = |start, goal| match g.coarse_route(start, goal) {
            Coarse::Route(cells) => cells,
            _ => panic!("a route through the three blocks"),
        };
        let first = route((0, 1), (2, 13));
        assert_eq!(format!("{:?}", g.levels), before);
        assert_eq!(g.override_entrance_place(0, (0, 1)), Some((0, 1)));
        // A search from the other side is not held to the first one's cells.
        assert_eq!(route((4, 1), (2, 13))[1], (4, 5));
        assert_eq!(route((0, 1), (2, 13)), first);
    }

    /// RequestPath's time limit (#300): each A* call stops when its stopwatch runs out. Spent at once, the coarse level
    /// has no route (the answer 5) and a fine leg falls short at the node it kept; with no limit both go to the goal.
    #[test]
    fn a_search_out_of_time_gives_up() {
        let spent = Mover {
            budget: Some(-1.0),
            ..Mover::default()
        };
        let g = row_of_blocks();
        assert!(g.search_route((2, 1), (2, 23), spent).is_none());
        assert!(
            g.search_route((2, 1), (2, 23), Mover::default())
                .is_some_and(|f| f.complete)
        );
        // A grid of no coarse level: the one fine leg.
        let flat = make(vec![0u8; 625], 25);
        let short = flat.search_route((2, 1), (2, 23), spent).expect("a search");
        assert!(!short.complete && short.barred.is_none());
        assert!(
            flat.search_route((2, 1), (2, 23), Mover::default())
                .is_some_and(|f| f.complete)
        );
    }

    #[test]
    fn two_stretches_in_a_row_that_fall_short_end_the_search_where_the_second_kept_node_is() {
        let mut g = row_of_blocks();
        // A wall of kind 8 across the whole column 6: the stretch to the first entrance (2, 7) cannot reach it, ends at
        // its kept node, the cell nearest it on this side; the next stretch, from there to (2, 12), falls short too and
        // the search ends as found short of the goal, as the engine's does (0x00A4D1F0's count at +0x48 over 1).
        for r in 0..25 {
            g.set_kind(r, 6, 8);
        }
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none());
        let end = *found.cells.last().unwrap();
        assert_eq!(end.1, 5, "{end:?}");
        // A goal in the first stretch's own block reached after one short stretch is a different search: with the wall
        // only at the middle entrance's neighbour rows the stretches go on and reach the goal.
        let mut open = row_of_blocks();
        for r in 0..25 {
            open.set_kind(r, 6, 8);
        }
        open.set_kind(20, 6, 1);
        // The wall has a gap far below the route (row 20); the first stretch goes round, so none falls short.
        let round = open.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(round.complete, "{:?}", round.cells.last());
    }

    /// `IsDoorCell` (0x00A45570): a cell of kind 7 is a door's (`CMP AL, 0x7` at 0x00A4558A).
    #[test]
    fn is_door_cell_0x00a45570_kind_7_is_a_door() {
        let mut g = make(vec![0u8; 4], 2);
        g.set_kind(1, 1, KIND_DOOR);
        assert!(g.is_door_cell(1, 1));
    }

    /// `IsDoorCell` (0x00A45570): any other kind, 6 and 8 either side of 7 included, is no door.
    #[test]
    fn is_door_cell_0x00a45570_any_other_kind_is_no_door() {
        let mut g = make(vec![0u8; 4], 2);
        for kind in (0..16).filter(|&k| k != KIND_DOOR) {
            g.set_kind(0, 0, kind);
            assert!(!g.is_door_cell(0, 0), "kind {kind}");
        }
    }

    /// `IsDoorCell` (0x00A45570) reads the kind bits alone (`CellKind` 0x00A49070's `AND AL, 0xf`): a door's cell with its
    /// placeable counter (bits 4-5) and ring counter (bits 6-7) set is still a door.
    #[test]
    fn is_door_cell_0x00a45570_reads_the_kind_bits_alone() {
        let g = make(vec![0xF0 | KIND_DOOR, 0xF0, 0, 0], 2);
        assert!(g.is_door_cell(0, 0));
        assert!(!g.is_door_cell(0, 1), "counters alone over kind 0");
    }

    /// `IsDoorCell` (0x00A45570): a cell off the grid is kind 9 (0x00A49076), no door.
    #[test]
    fn is_door_cell_0x00a45570_off_the_grid_is_no_door() {
        let g = make(vec![KIND_DOOR; 4], 2);
        assert_eq!(g.kind(2, 0), OFF_GRID);
        for (r, c) in [(-1, 0), (0, -1), (2, 0), (0, 2)] {
            assert!(!g.is_door_cell(r, c), "({r}, {c})");
        }
    }

    /// `IsDoorCell` (0x00A45570) reads its node as the row (low 16 bits, 0x00A4557D) and the column (high 16, 0x00A45579),
    /// `CellKind`'s row and column: on a grid of 2 rows by 3 columns a door at row 0, column 2 is found there, not at
    /// row 2, column 0 (off the grid).
    #[test]
    fn is_door_cell_0x00a45570_takes_the_row_then_the_column() {
        let mut g = make(vec![0u8; 6], 0);
        g.rows = 2;
        g.columns = 3;
        g.set_kind(0, 2, KIND_DOOR);
        assert!(g.is_door_cell(0, 2));
        assert!(!g.is_door_cell(2, 0));
    }

    #[test]
    fn a_stretch_whose_path_crosses_a_shut_doors_cell_is_the_answer_6_at_the_cell_nearest_its_end() {
        let mut g = row_of_blocks();
        // A door of two kind 7 cells in a wall of kind 8 across column 8, rows 2 and 3, in the second block: the path
        // from the first block's entrance to the third's crosses (2, 8) and (3, 8) or one of them; the barred cell is the
        // last on the walk, and the stretches' ends are open cells (the coarse nodes are not on the door).
        for r in 0..25 {
            g.set_kind(r, 8, 8);
        }
        g.set_kind(2, 8, 7);
        g.set_kind(3, 8, 7);
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert_eq!(found.barred, Some((2, 8)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let route = g.find_route(a, b, Mover::default()).expect("an answer");
        assert!(route.points.is_empty());
        assert_eq!(route.barred.map(|p| g.cell_of(p)), Some((2, 8)));
        // The 6 comes from the leg that ends on the door (0x00A4D1F0), one leg a driver call: the first level's plan is
        // call 1 (one level, no super A*), the first leg, to the second block's entrance (2, 7) short of the door, call
        // 2, so the door's leg is call 3 at the earliest; until then RequestPath answers 4 (DAOLib dev/PATHFINDING.md
        // sections 8 and 10). It is the call the search counted.
        assert_eq!(route.call, found.calls);
        assert!(route.call >= 3, "{}", route.call);
        // The search reads the live grid at each call: the door opened before that call (its open patch, here the two
        // cells walkable again), the walk asked again goes through.
        let mut opened = g.clone();
        opened.set_kind(2, 8, 1);
        opened.set_kind(3, 8, 1);
        let through = opened.find_route(a, b, Mover::default()).expect("an answer");
        assert!(through.barred.is_none() && through.points.len() >= 2);
        // A found path is first walked on its first leg's call, not the search's last: with the wall's only gap far
        // below the line (no straight walk), the first level's plan answers 4 on call 1 (0x00A4D8E0, one level), the
        // first leg 3 on call 2 (0x00A4D1F0), which the move update walks (0x007A935F).
        let mut round = row_of_blocks();
        for r in 0..25 {
            round.set_kind(r, 8, 8);
        }
        round.set_kind(20, 8, 1);
        let detour = round.find_route(a, b, Mover::default()).expect("an answer");
        assert!(
            detour.barred.is_none() && detour.points.len() > 2,
            "{:?}",
            detour.points
        );
        assert_eq!(detour.call, 2);
        let whole = round.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert_eq!(whole.first_leg, 2);
        assert!(whole.calls > whole.first_leg, "{} {}", whole.calls, whole.first_leg);
        // No door, no 6.
        let open = row_of_blocks();
        assert!(
            open.search_route((2, 1), (2, 23), Mover::default())
                .expect("a search")
                .barred
                .is_none()
        );
    }

    /// A one-cell patch whose cell lands under the point `at` + (0.25, 0.25) of a 0.5 m grid.
    fn one_cell_patch() -> WalkPatch {
        WalkPatch {
            columns: 1,
            rows: 1,
            cell: 0.5,
            base: Vec2::ZERO,
            padding: 0.25,
            cells: vec![1],
        }
    }

    /// `Geometry::SegmentIntersection2D` (0x0074BBC0): two segments crossing inside both answer the crossing,
    /// p0 + t (p1 - p0) (0x0074BC86-0x0074BCA2).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_crossing_segments_meet_at_the_crossing() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
            Vec2::new(2.0, 0.0),
        );
        assert_eq!(hit, Some(Vec2::new(1.0, 1.0)));
        let hit = segment_intersection_2d(
            Vec2::new(-1.0, 3.0),
            Vec2::new(3.0, 3.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(2.0, 5.0),
        );
        assert_eq!(hit, Some(Vec2::new(2.0, 3.0)));
    }

    /// 0x0074BBC0: a zero cross product (parallel segments, collinear ones that overlap too) meets nothing
    /// (0x0074BBF3-0x0074BC11).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_parallel_and_collinear_segments_meet_nothing() {
        let parallel = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
        );
        assert_eq!(parallel, None);
        let overlapping = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(3.0, 0.0),
        );
        assert_eq!(overlapping, None);
    }

    /// 0x0074BBC0: q's line meeting p's before p0 (t < 0) is no hit (0x0074BC58-0x0074BC5F).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_before_p0_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(-1.0, -1.0),
            Vec2::new(-1.0, 1.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: q's line meeting p's past p1 (t > 1) is no hit (0x0074BC61-0x0074BC6A).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_past_p1_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, -1.0),
            Vec2::new(2.0, 1.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: p's line meeting q's before q0 (u < 0) is no hit (0x0074BC6C-0x0074BC79).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_before_q0_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 2.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: p's line meeting q's past q1 (u > 1) is no hit (0x0074BC7B-0x0074BC84).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_past_q1_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, -2.0),
            Vec2::new(1.0, -1.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: the range tests are strict (FCOM's less-than alone fails them), so a crossing at an end of either
    /// segment, t or u 0 or 1, is a hit at that end.
    #[test]
    fn segment_intersection_2d_0x0074bbc0_the_ends_are_inclusive() {
        let end = Vec2::new(1.0, 0.0);
        // t = 1: at p1.
        assert_eq!(
            segment_intersection_2d(Vec2::new(0.0, 0.0), end, Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0)),
            Some(end)
        );
        // t = 0: at p0.
        assert_eq!(
            segment_intersection_2d(end, Vec2::new(2.0, 0.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0)),
            Some(end)
        );
        // u = 0: at q0.
        assert_eq!(
            segment_intersection_2d(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), end, Vec2::new(1.0, 1.0)),
            Some(end)
        );
        // u = 1: at q1.
        assert_eq!(
            segment_intersection_2d(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(1.0, 1.0), end),
            Some(end)
        );
    }

    /// 0x0074BBC0 reads and writes x and y alone (nothing past offset 4): points differing only in z meet at the same
    /// place.
    #[test]
    fn segment_intersection_2d_0x0074bbc0_reads_x_and_y_alone() {
        let low = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ];
        let high = [
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(2.0, 2.0, -3.0),
            Vec3::new(0.0, 2.0, 9.0),
            Vec3::new(2.0, 0.0, 1.0),
        ];
        let meet = |v: [Vec3; 4]| segment_intersection_2d(v[0].xy(), v[1].xy(), v[2].xy(), v[3].xy());
        assert_eq!(meet(low), Some(Vec2::new(1.0, 1.0)));
        assert_eq!(meet(high), meet(low));
    }

    /// 0x0074BBC0 stores t as a float (0x0074BC34) and makes the point from that float: from (0, 0) to (29, 0) against
    /// x = 15, t = 15/29 rounds down by a third of its last bit, and 29 t is then 15 less one of its last bit, not 15.
    #[test]
    fn segment_intersection_2d_0x0074bbc0_the_point_is_made_from_t_rounded_to_a_float() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(29.0, 0.0),
            Vec2::new(15.0, -1.0),
            Vec2::new(15.0, 1.0),
        )
        .expect("the segments cross");
        assert_eq!(hit, Vec2::new(14.999999, 0.0));
        assert_ne!(hit.x, 15.0);
    }

    /// `CCPlaceable::GetPatchUseSpot` (0x0074DFB0) over 0x0074BBC0: the segment from the patch's centre to a user
    /// outside it meets the edge facing the user, and the spot is that point pushed out by PersonalSpace.
    #[test]
    fn use_spot_pushes_out_from_the_edge_the_centre_to_user_segment_meets() {
        let g = make(vec![0u8; 400], 20);
        let ring = UseRing {
            personal_space: 0.5,
            interact: 0.0,
            door: false,
            area_transition: false,
            retry: false,
            circle: crate::world::doors::no_patch_radius(0.5),
        };
        // The facing +y leaves the patch unturned: its rectangle is (4.75, 4.75)-(5.75, 5.75), its centre (5.25, 5.25).
        let at = Vec2::new(5.0, 5.0);
        let user = Vec2::new(8.25, 5.25);
        let spot = g
            .melee_ring_spot(
                Some(&one_cell_patch()),
                at.extend(0.0),
                Vec2::Y,
                user.extend(0.0),
                ring,
                &|_| true,
                None,
                &SafeProbe::default(),
            )
            .expect("a free spot");
        // The east edge x = 5.75, then 0.5 on.
        assert!((spot - Vec2::new(6.25, 5.25)).length() < 1e-5, "{spot:?}");
    }

    /// 0x0074DFB0 over 0x0074BBC0: a user inside the patch's rectangle meets no edge, is nearer the centre than its
    /// first corner and stays where it is (the answer -1). The test is in space (0x0074E598, 0x0074E5AB) with the centre
    /// at the user's z (0x0074E301): a user above or below the placeable is no farther from the centre for it, and stays.
    #[test]
    fn use_spot_leaves_a_user_inside_the_rectangle_where_it_is() {
        let g = make(vec![0u8; 400], 20);
        let user = Vec2::new(5.4, 5.3);
        for dz in [0.0, 3.0, -3.0] {
            let spot = spot_of(&g, &one_cell_patch(), Vec2::Y, user, dz, plain_ring(), &|_| true);
            assert_eq!(spot, Some(user), "dz {dz}");
        }
    }

    /// Fixture: the placeable's place in the use-spot tests.
    const PLACE: Vec2 = Vec2::new(5.0, 5.0);

    /// Fixture: a user of PersonalSpace 0.5 and a placeable of no InteractRadius that is no door.
    fn plain_ring() -> UseRing {
        UseRing {
            personal_space: 0.5,
            interact: 0.0,
            door: false,
            area_transition: false,
            retry: false,
            circle: crate::world::doors::no_patch_radius(0.5),
        }
    }

    /// The use spot of a placeable at [`PLACE`] for a user `dz` above it, no scene and an empty probe.
    fn spot_of(
        g: &WalkGrid,
        patch: &WalkPatch,
        facing: Vec2,
        user: Vec2,
        dz: f32,
        ring: UseRing,
        sees: &dyn Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        g.melee_ring_spot(
            Some(patch),
            PLACE.extend(0.0),
            facing,
            user.extend(dz),
            ring,
            sees,
            None,
            &SafeProbe::default(),
        )
    }

    fn near(a: Option<Vec2>, b: Vec2) -> bool {
        a.is_some_and(|a| (a - b).length() < 1e-4)
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the rectangle runs from the first cell's point less 0.5 m to the last cell's plus
    /// 0.5 m (CellPosition 0x00A49B70 at the four corner cells) and is turned from +y to the facing (Quaternion::FromTo
    /// 0x004EDF80) about the placeable. A 2 by 1 patch faced +x has its long side along -y: its rectangle is x 4.75 to 5.75,
    /// y 3.75 to 5.25, its centre (5.25, 4.5), and a user due east of the centre comes to the east edge x = 5.75.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_turns_the_rectangle_by_the_facing() {
        let g = make(vec![0u8; 400], 20);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        let spot = spot_of(&g, &patch, Vec2::X, Vec2::new(9.0, 4.5), 0.0, plain_ring(), &|_| true);
        assert!(near(spot, Vec2::new(6.25, 4.5)), "{spot:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): a line from the centre through a corner meets the edges there (0x0074E286 to
    /// 0x0074E2F2, the first edge met in order), and the spot is the corner pushed on along the line.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_a_line_through_a_corner_takes_the_corner() {
        let g = make(vec![0u8; 400], 20);
        let spot = spot_of(
            &g,
            &one_cell_patch(),
            Vec2::Y,
            Vec2::new(8.25, 8.25),
            0.0,
            plain_ring(),
            &|_| true,
        );
        let corner = Vec2::new(5.75, 5.75);
        assert!(near(spot, corner + Vec2::new(1.0, 1.0).normalized() * 0.5), "{spot:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the edge point and the centre both take the user's z (0x0074E301, 0x0074E308), so the
    /// push is along the plane's unit direction whatever the heights: a user 2 m above or below gets the same spot.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_pushes_in_the_plane_whatever_the_heights() {
        let g = make(vec![0u8; 400], 20);
        for dz in [0.0, 2.0, -2.0] {
            let spot = spot_of(
                &g,
                &one_cell_patch(),
                Vec2::Y,
                Vec2::new(8.25, 5.25),
                dz,
                plain_ring(),
                &|_| true,
            );
            assert!(near(spot, Vec2::new(6.25, 5.25)), "dz {dz}: {spot:?}");
        }
    }

    /// `GetPatchUseSpot` (0x0074DFB0): a door's extra push is 0.25 for an area transition (HasLosMask 0x0074D250, the float
    /// at 0x00AFF3E8), else 0.75 of the patch's long side (0x00AF0C38 x 0x00AE7FE8) up to 2.5 (0x00B03B08); no door, none.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_a_doors_extra_push() {
        let g = make(vec![0u8; 400], 20);
        let user = Vec2::new(9.5, 5.25);
        let door = |area_transition| UseRing {
            door: true,
            area_transition,
            ..plain_ring()
        };
        // One cell of 0.5 m: east edge 5.75, then 0.5 and the extra.
        let one = |ring| spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, ring, &|_| true);
        assert!(near(one(plain_ring()), Vec2::new(6.25, 5.25)));
        assert!(near(one(door(true)), Vec2::new(6.5, 5.25)));
        assert!(near(one(door(false)), Vec2::new(6.25 + 0.375, 5.25)));
        // Eight cells long, 4 m: 0.75 of it is 3, held to 2.5. Placed at (1, 5), the rectangle runs x 0.75 to 5.25.
        let long = WalkPatch {
            columns: 8,
            ..one_cell_patch()
        };
        let spot = g.melee_ring_spot(
            Some(&long),
            Vec3::new(1.0, 5.0, 0.0),
            Vec2::Y,
            Vec3::new(9.5, 5.25, 0.0),
            door(false),
            &|_| true,
            None,
            &SafeProbe::default(),
        );
        // East edge x = 1 + 4.25 = 5.25, then 0.5 + 2.5.
        assert!(near(spot, Vec2::new(8.25, 5.25)), "{spot:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): a line spot strictly farther from the centre than the user (0x0074E44F, `TEST
    /// AH,0x41`) leaves the user where it is (the answer -1).
    #[test]
    fn get_patch_use_spot_0x0074dfb0_a_user_nearer_than_the_spot_stays() {
        let g = make(vec![0u8; 400], 20);
        // East edge 5.75, the spot would be 6.25.
        let user = Vec2::new(5.9, 5.25);
        let spot = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, plain_ring(), &|_| true);
        assert_eq!(spot, Some(user));
    }

    /// Fixture for the side spots: a grid whose line spot is blocked, a user whose way from the centre (3, -1) has the dot
    /// -1/sqrt(10) with the facing +y, the centre, and the side spots' distance from it for [`plain_ring`]: PersonalSpace
    /// 0.5 + InteractRadius 0 + 0.5 + |facing . direction|.
    fn side_spot_case() -> (WalkGrid, Vec2, Vec2, f32) {
        let mut g = make(vec![0u8; 400], 20);
        let centre = Vec2::new(5.25, 5.25);
        let user = Vec2::new(8.25, 4.25);
        let way = (user - centre).normalized();
        let line = Vec2::new(5.75, 5.25 + way.y / way.x * 0.5) + way * 0.5;
        let (row, column) = g.cell_of(line);
        g.set_kind(row, column, BLOCKED_KIND);
        (g, user, centre, 0.5 + 0.0 + 0.5 + way.y.abs())
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the near side spot is the centre moved along the facing by InteractRadius +
    /// PersonalSpace + 0.5 + |facing . direction| (0x0074E473-0x0074E540), the facing first negated where that dot is
    /// negative (0x0074E4B3) so the spot is on the line's side: here -y. With the line spot blocked 0x0074F240 takes it.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_the_near_side_spot_follows_the_facing_turned_to_the_line() {
        let (g, user, centre, along) = side_spot_case();
        let near_side = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, plain_ring(), &|_| true);
        assert!(near(near_side, centre - Vec2::Y * along), "{near_side:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the far side spot is the centre moved the same distance the other way along the
    /// turned facing (0x0074E543-0x0074E57B, `FCHS`): here +y. 0x0074F240's retry takes the far one alone.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_the_far_side_spot_is_the_near_one_mirrored_in_the_centre() {
        let (g, user, centre, along) = side_spot_case();
        let retry = UseRing {
            retry: true,
            ..plain_ring()
        };
        let far_side = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, retry, &|_| true);
        assert!(near(far_side, centre + Vec2::Y * along), "{far_side:?}");
    }

    /// `MeleeRingSpot` (0x0074F240) for a placeable at [`PLACE`] facing +y, a user on its floor.
    fn ring_spot(
        g: &WalkGrid,
        patch: Option<&WalkPatch>,
        user: Vec2,
        ring: UseRing,
        sees: &dyn Fn(Vec2) -> bool,
        probe: &SafeProbe,
    ) -> Option<Vec2> {
        g.melee_ring_spot(
            patch,
            PLACE.extend(0.0),
            Vec2::Y,
            user.extend(0.0),
            ring,
            sees,
            None,
            probe,
        )
    }

    /// Fixture: a door that is an area transition (its extra 0.25), for [`plain_ring`]'s user.
    fn door_ring() -> UseRing {
        UseRing {
            door: true,
            area_transition: true,
            ..plain_ring()
        }
    }

    /// A user GetPatchUseSpot leaves where it is (-1) is the answer at once (0x0074F3BD, 0x0074F62B): no spot is tested, so
    /// even on a grid of walls, with nothing seen, the answer is the user's place.
    #[test]
    fn melee_ring_spot_0x0074f240_a_user_the_patch_leaves_is_the_answer_untested() {
        let g = make(vec![BLOCKED_KIND; 400], 20);
        let asked = std::cell::Cell::new(0);
        let sees = |_: Vec2| {
            asked.set(asked.get() + 1);
            false
        };
        let probe = SafeProbe::default();
        // Inside the rectangle near its centre, and nearer the centre than the line spot (6.25, 5.25) would be.
        for user in [Vec2::new(5.4, 5.3), Vec2::new(5.9, 5.25)] {
            assert_eq!(
                ring_spot(&g, Some(&one_cell_patch()), user, door_ring(), &sees, &probe),
                Some(user)
            );
        }
        assert_eq!(asked.get(), 0);
    }

    /// With no spot from the patch (0) the one spot is on the circle about the placeable (0x0074F31B..0x0074F3B8): the user
    /// within the radius (its distance squared at most the radius squared, so one on the circle too), else the placeable
    /// moved toward the user by the radius. Here 4 PersonalSpaces, 2 m.
    #[test]
    fn melee_ring_spot_0x0074f240_with_no_patch_takes_the_user_within_the_circle_else_its_rim() {
        let g = make(vec![0u8; 400], 20);
        let probe = SafeProbe::default();
        let spot = |user: Vec2| ring_spot(&g, None, user, plain_ring(), &|_| true, &probe);
        assert!(near(spot(Vec2::new(6.0, 5.0)), Vec2::new(6.0, 5.0)));
        assert!(near(spot(Vec2::new(7.0, 5.0)), Vec2::new(7.0, 5.0)), "on the circle");
        assert!(near(spot(Vec2::new(9.0, 5.0)), Vec2::new(7.0, 5.0)));
        assert!(near(spot(Vec2::new(5.0, 2.0)), Vec2::new(5.0, 3.0)));
    }

    /// With three spots (1) they are tried line spot, near side, far side (0x0074F409, 0x0074F461, 0x0074F4D3): a door
    /// that sees none is asked of each in that order.
    #[test]
    fn melee_ring_spot_0x0074f240_tries_the_line_spot_then_the_near_side_then_the_far_side() {
        let g = make(vec![0u8; 400], 20);
        let seen = std::cell::RefCell::new(Vec::new());
        let sees = |p: Vec2| {
            seen.borrow_mut().push(p);
            false
        };
        ring_spot(
            &g,
            Some(&one_cell_patch()),
            Vec2::new(8.25, 5.25),
            door_ring(),
            &sees,
            &SafeProbe::default(),
        );
        let seen = seen.into_inner();
        // The east edge 5.75 and 0.25 + 0.5 on; the centre (5.25, 5.25) and 1 m along +y and back.
        let want = [Vec2::new(6.5, 5.25), Vec2::new(5.25, 6.25), Vec2::new(5.25, 4.25)];
        assert_eq!(seen.len(), want.len(), "{seen:?}");
        for (p, w) in seen.iter().zip(want) {
            assert!(near(Some(*p), w), "{seen:?}");
        }
    }

    /// A spot is accepted when it is free at the user's own movement radius (`MovementPath::IsFree` 0x00A62A90: the stamp
    /// radius of its PersonalSpace, halved) and, for a door, seen (0x0074F444): a user of PersonalSpace 2 (IsFree's radius
    /// 0.6) finds the line spot (8, 5.25) shut by a wall 0.56 m off, so the near side is the first asked to be seen; one
    /// not seen is passed over for the far side.
    #[test]
    fn melee_ring_spot_0x0074f240_takes_a_spot_free_for_the_user_and_seen_by_a_door() {
        let mut g = make(vec![0u8; 400], 20);
        // The cell whose middle is (8.25, 5.75).
        g.set_kind(11, 16, BLOCKED_KIND);
        let ring = UseRing {
            personal_space: 2.0,
            circle: crate::world::doors::no_patch_radius(2.0),
            ..door_ring()
        };
        let seen = std::cell::RefCell::new(Vec::new());
        let sees = |p: Vec2| {
            seen.borrow_mut().push(p);
            seen.borrow().len() >= 2
        };
        let found = ring_spot(
            &g,
            Some(&one_cell_patch()),
            Vec2::new(8.25, 5.25),
            ring,
            &sees,
            &SafeProbe::default(),
        );
        let seen = seen.into_inner();
        // The side spots 2 + 0.5 from the centre along the facing.
        let (near_side, far_side) = (Vec2::new(5.25, 7.75), Vec2::new(5.25, 2.75));
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(
            near(Some(seen[0]), near_side) && near(Some(seen[1]), far_side),
            "{seen:?}"
        );
        assert!(near(found, far_side), "{found:?}");
    }

    /// Retry (the 5th argument, 0x0074F407 and 0x0074F47D) skips the line spot and the near side; a placeable with no
    /// patch has the circle's one spot alone, which is then not tried: the search about the placeable answers.
    #[test]
    fn melee_ring_spot_0x0074f240_retry_skips_a_patchless_placeables_one_spot() {
        let g = make(vec![0u8; 400], 20);
        let probe = SafeProbe::default();
        let user = Vec2::new(9.0, 5.0);
        let retry = UseRing {
            retry: true,
            ..plain_ring()
        };
        assert!(near(
            ring_spot(&g, None, user, plain_ring(), &|_| true, &probe),
            Vec2::new(7.0, 5.0)
        ));
        assert!(near(ring_spot(&g, None, user, retry, &|_| true, &probe), PLACE));
    }

    /// An accepted spot is asked GetSafeLocation within 3 m, a door's within 1.5 m (0x0074F54C, 0x0074F554 at 0x0074F591):
    /// with IsLocationSafe's IsFree at 2.5 m and a wall of cell middles down x = 7.25, a point is safe at x 4.75 between
    /// two rows' middles: 1.5 m from the line spot (6.25, 5.25), found on its ring's left side; a door's line spot
    /// (6.5, 5.25) has none within 1.5 m, and the search about the placeable (5, 5) answers its first ring's left side.
    #[test]
    fn melee_ring_spot_0x0074f240_searches_about_an_accepted_spot_within_its_reach() {
        let mut g = make(vec![0u8; 400], 20);
        for row in 0..20 {
            g.set_kind(row, 14, BLOCKED_KIND);
        }
        let probe = SafeProbe {
            half: 5.0,
            ..Default::default()
        };
        let user = Vec2::new(8.25, 5.25);
        let plain = ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &probe);
        assert!(near(plain, Vec2::new(4.75, 4.0)), "{plain:?}");
        let door = ring_spot(&g, Some(&one_cell_patch()), user, door_ring(), &|_| true, &probe);
        assert!(near(door, Vec2::new(4.75, 5.0)), "{door:?}");
    }

    /// With no spot accepted, GetSafeLocation about the placeable's own place (+0x120, 0x0074F611), not the rectangle's
    /// centre, within max(half diagonal, 1) + 0.5 + R + InteractRadius (0x0074F5A3..0x0074F5E8), R the circle's radius
    /// where the spot came from the circle (0x0074F324): a placeable walled in to 2 m about it is reached on the ring at
    /// 2.25 m, within 1 + 0.5 + 2 but past 1 + 0.5 + its user's PersonalSpace.
    #[test]
    fn melee_ring_spot_0x0074f240_falls_back_about_the_placeable_within_the_circles_reach() {
        let g = make(vec![0u8; 400], 20);
        let probe = SafeProbe::default();
        let unseen = ring_spot(
            &g,
            Some(&one_cell_patch()),
            Vec2::new(8.25, 5.25),
            door_ring(),
            &|_| false,
            &probe,
        );
        assert_eq!(
            unseen,
            Some(PLACE),
            "the placeable's place, not the centre (5.25, 5.25)"
        );
        let mut walled = make(vec![0u8; 400], 20);
        for row in 6..=13 {
            for column in 6..=13 {
                walled.set_kind(row, column, BLOCKED_KIND);
            }
        }
        let found =
            ring_spot(&walled, None, Vec2::new(9.0, 5.0), plain_ring(), &|_| true, &probe).expect("the ring at 2.25 m");
        let off = found - PLACE;
        assert_eq!(off.x.abs().max(off.y.abs()), 2.25, "{found:?}");
    }

    /// Each GetSafeLocation candidate is IsLocationSafe's for the user (0x0073DE70 over the probe): a creature standing on
    /// the line spot refuses it, and a ring point about it is taken instead.
    #[test]
    fn melee_ring_spot_0x0074f240_asks_is_location_safe_for_the_user() {
        let g = make(vec![0u8; 400], 20);
        let user = Vec2::new(8.25, 5.25);
        let line = Vec2::new(6.25, 5.25);
        let clear = SafeProbe {
            half: 0.3,
            ..Default::default()
        };
        let found = ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &clear);
        assert!(near(found, line), "{found:?}");
        let crowded = SafeProbe {
            discs: vec![crate::world::placement::Disc {
                id: 1,
                centre: line,
                radius: 0.3,
            }],
            ..clear
        };
        let found =
            ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &crowded).expect("a ring point");
        assert!(found.distance(line) > 1e-3, "{found:?}");
        let off = found - line;
        assert!(off.x.abs().max(off.y.abs()) <= SPOT_REACH);
    }

    /// A detected trap counts its patch's cells into bits 4-5 and undetecting clears them (0x00A490B0, 0x00A49110); the
    /// cap is 3, the floor 0, the kind is left alone, and the straight walk and the step cost then mind it.
    #[test]
    fn a_detected_trap_counts_its_cells_and_undetecting_clears_them() {
        let mut g = make(vec![0u8; 100], 10);
        let patch = one_cell_patch();
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        assert!(g.direct(a, b, class0));
        let before = g.step_cost((4, 4), false, class0, true, (9, 9));
        g.set_kind(4, 4, 6);
        let (at, facing) = (TRAP_AT, Vec2::Y);
        g.count_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 1);
        assert_eq!(g.kind(4, 4), 6);
        // Detected twice is counted once (0x0074FBDC: the flag unchanged).
        g.count_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 1);
        g.set_kind(4, 4, 0);
        assert!(!g.direct(a, b, class0));
        assert_eq!(g.step_cost((4, 4), false, class0, true, (9, 9)), before + 2.0);
        g.uncount_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 0);
        assert!(g.direct(a, b, class0));
        // Undetected twice is taken off once.
        g.add_counter(TRAP_CELL.0, TRAP_CELL.1);
        g.uncount_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 1);
        g.remove_counter(TRAP_CELL.0, TRAP_CELL.1);
        // The cap of 3, and the floor.
        for _ in 0..5 {
            g.add_counter(4, 4);
        }
        assert_eq!(g.placeable_counter(4, 4), 3);
        for _ in 0..5 {
            g.remove_counter(4, 4);
        }
        assert_eq!(g.placeable_counter(4, 4), 0);
    }

    /// `LookAheadApproach` (0x00A62C90) tests its lines with `CanWalkStraightInArea` (0x00A46760) flags 1, 1: a creature's stamp
    /// (kind 6 for class 0) and the placeable counter do not block the line, a wall (kind 7, kind 8 and up) does.
    #[test]
    fn the_look_aheads_straight_walk_ignores_stamps_and_the_counter_but_not_walls() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let look_ahead = |g: &WalkGrid| g.direct_flagged(a.extend(0.0), b.extend(0.0), class0, true, true);
        g.set_kind(4, 4, 6);
        assert!(!g.direct(a, b, class0));
        assert!(look_ahead(&g), "a stamp does not block");
        g.set_kind(4, 4, 0);
        g.add_counter(4, 4);
        assert!(!g.direct(a, b, class0));
        assert!(look_ahead(&g), "the counter is not asked");
        g.remove_counter(4, 4);
        g.set_kind(4, 4, 7);
        assert!(!look_ahead(&g), "kind 7 blocks");
        g.set_kind(4, 4, 8);
        assert!(!look_ahead(&g), "kind 8 blocks");
    }

    /// A class 0 mover one cell wide, for `World::CanWalkStraight`'s tests.
    const NARROW: Mover = Mover {
        size: 0.5,
        class: 0,
        budget: None,
    };

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): no grid for the from location's area answers false (0x00A46728
    /// to 0x00A4674E), whatever the flags.
    #[test]
    fn can_walk_straight_0x00a46710_no_grid_answers_false() {
        let (a, b) = (Vec2::new(1.0, 1.0), Vec2::new(4.0, 1.0));
        for (flag_a, ignore_counter) in [(false, false), (true, true), (true, false), (false, true)] {
            assert!(!WalkGrid::can_walk_straight(
                None,
                a.extend(0.0),
                b.extend(0.0),
                NARROW,
                flag_a,
                ignore_counter
            ));
        }
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): with a grid, a clear line answers true (0x00A4674A).
    #[test]
    fn can_walk_straight_0x00a46710_a_clear_line_answers_true() {
        let g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            false
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            true
        ));
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): with a grid, a wall across the line answers false (0x00A4674E).
    #[test]
    fn can_walk_straight_0x00a46710_a_blocked_line_answers_false() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        g.set_kind(4, 4, 7);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            false
        ));
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            true
        ));
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710) passes both flags on unchanged (0x00A46732, 0x00A4673D): flag A
    /// lets a creature's stamp pass, flag B leaves the placeable counter unasked, each alone.
    #[test]
    fn can_walk_straight_0x00a46710_passes_its_flags_on() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        g.set_kind(4, 4, 6);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            true
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            false
        ));
        g.set_kind(4, 4, 0);
        g.add_counter(4, 4);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            false
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            true
        ));
    }

    /// `Pathfinding::World::CanWalkStraightInArea` (0x00A46760): with the area's grid, the answer is `CanWalkStraight`'s
    /// (0x00A4BB80) on it with the caller's flags as given (0x00A46773-0x00A46790), for each flag pair and each line.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_answers_the_grids_straight_walk_with_the_flags_given() {
        let class1 = Mover { class: 1, ..NARROW };
        let flags = [(false, false), (false, true), (true, false), (true, true)];
        for (kind, counter) in [(0, false), (6, false), (5, false), (0, true), (7, false), (8, false)] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
            g.set_kind(4, 4, kind);
            if counter {
                g.add_counter(4, 4);
            }
            for m in [NARROW, class1] {
                for (flag_a, flag_b) in flags {
                    assert_eq!(
                        WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), m, flag_a, flag_b),
                        g.direct_flagged(a.extend(0.0), b.extend(0.0), m, flag_a, flag_b),
                        "kind {kind}, counter {counter}, class {}, flags {flag_a} {flag_b}",
                        m.class
                    );
                }
            }
        }
    }

    /// 0x00A46760 with flag A (LookAheadApproach's 1): a creature's stamp, kind 6 for class 0 and 5 for any other, does not
    /// block the line it blocks with the flag clear.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_flag_a_lets_a_creature_stamp_pass() {
        let class1 = Mover { class: 1, ..NARROW };
        for (kind, m) in [(6, NARROW), (5, class1)] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
            g.set_kind(4, 4, kind);
            assert!(
                !WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), m, false, true),
                "kind {kind}"
            );
            assert!(
                WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), m, true, true),
                "kind {kind}"
            );
        }
    }

    /// 0x00A46760 with flag B (LookAheadApproach's 1): a cell's placeable counter is not asked, so it does not block the line
    /// it blocks with the flag clear.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_flag_b_leaves_the_counter_unasked() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        g.add_counter(4, 4);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            false
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            true
        ));
    }

    /// 0x00A46760 with both flags set: kind 7 and kinds 8 and up still block the line.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_both_flags_still_mind_walls() {
        for kind in [7u8, 8, 9, 15] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
            g.set_kind(4, 4, kind);
            assert!(
                !WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), NARROW, true, true),
                "kind {kind}"
            );
        }
    }

    /// 0x00A46771 to 0x00A46799: an area with no grid answers false, whatever the flags; LookAheadApproach (0x00A62C90)
    /// given that answer finds no clear waypoint and leaves the path as it was.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_with_no_grid_is_false_and_cuts_nothing() {
        let (a, b) = (Vec2::new(1.0, 1.0), Vec2::new(4.0, 1.0));
        for (flag_a, flag_b) in [(false, false), (true, true), (true, false), (false, true)] {
            assert!(!WalkGrid::can_walk_straight(
                None,
                a.extend(0.0),
                b.extend(0.0),
                NARROW,
                flag_a,
                flag_b
            ));
        }
        let original = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        let mut path = original.clone();
        let cut = crate::game::approach::look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            crate::game::approach::LOOK_AHEAD_BUDGET,
            |p, q| WalkGrid::can_walk_straight(None, p, q, NARROW, true, true),
            || 0.0,
        );
        assert!(!cut);
        assert_eq!(path, original);
    }

    /// Fixture: a narrow mover of class 0 (its size one cell, not over it).
    fn narrow0() -> Mover {
        Mover {
            size: 0.5,
            class: 0,
            budget: None,
        }
    }

    /// `MovementPath::Direct` (0x00A626F0): CanWalkStraight (0x00A46710) of the path's start and goal answers an open line
    /// true and a line over a wall false, whatever the flags.
    #[test]
    fn direct_0x00a626f0_answers_the_straight_walk_of_start_and_goal() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let flags = [(false, false), (false, true), (true, false), (true, true)];
        for (flag_a, ignore) in flags {
            assert!(
                g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), flag_a, ignore),
                "{flag_a} {ignore}"
            );
        }
        g.set_kind(5, 4, 7);
        for (flag_a, ignore) in flags {
            assert!(
                !g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), flag_a, ignore),
                "{flag_a} {ignore}"
            );
        }
    }

    /// `MovementPath::Direct` (0x00A626FE-0x00A6270B): the test is for the path's own mover's size. A mover wider than a
    /// cell is refused by any blocked cell of the 3 by 3 about a sample; a narrow one in a pocket (walls on both sides) passes.
    #[test]
    fn direct_0x00a626f0_tests_the_line_for_the_movers_own_size() {
        let mut g = make(vec![0u8; 100], 10);
        let spot = g.centre(5, 5).xy();
        let near = spot + Vec2::new(0.1, 0.0);
        g.set_kind(4, 4, 7);
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        let wide = Mover {
            size: 0.8,
            class: 0,
            budget: None,
        };
        assert!(g.direct_flagged(spot.extend(0.0), near.extend(0.0), narrow0(), false, true));
        assert!(!g.direct_flagged(spot.extend(0.0), near.extend(0.0), wide, false, true));
    }

    /// `MovementPath::Direct`'s first flag (param_2, CanWalkStraight's flagA, 0x00A4BD78 and 0x00A4BD91): set, a creature
    /// stamp (kind 6 for class 0, kind 5 for any other) does not block; clear, it does.
    #[test]
    fn direct_0x00a626f0_first_flag_lets_creature_stamps_pass() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let class1 = Mover { class: 1, ..narrow0() };
        for (kind, mover) in [(6, narrow0()), (5, class1)] {
            g.set_kind(5, 4, kind);
            assert!(
                !g.direct_flagged(a.extend(0.0), b.extend(0.0), mover, false, false),
                "kind {kind}"
            );
            assert!(
                g.direct_flagged(a.extend(0.0), b.extend(0.0), mover, true, false),
                "kind {kind}"
            );
        }
    }

    /// `MovementPath::Direct`'s second flag (param_3, CanWalkStraight's ignoreCounter, 0x00A4BD2C): set, a sample's
    /// placeable counter is not asked; clear, a non-zero counter blocks the line.
    #[test]
    fn direct_0x00a626f0_second_flag_leaves_the_placeable_counter_unasked() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        assert!(!g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, false));
        assert!(g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, true));
    }

    /// ChooseAwayGoal's call (`Direct(0, 1)`, PUSH 1, PUSH 0 at 0x007A5788 and 0x007A58D4): a placeable's counter on the
    /// line does not refuse the away goal, another creature's stamp does.
    #[test]
    fn direct_0x00a626f0_as_choose_away_goal_asks_it_minds_stamps_not_the_counter() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        assert!(g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, true));
        g.remove_counter(5, 4);
        g.set_kind(5, 4, 6);
        assert!(!g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, true));
    }

    /// RequestPath's call (`Direct(0, 0)`, 0x0073ED8C-0x0073ED92, [`WalkGrid::direct`]): a creature stamp and the placeable
    /// counter both block the straight walk of the ends.
    #[test]
    fn direct_0x00a626f0_as_request_path_asks_it_minds_stamps_and_the_counter() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        assert!(!g.direct(a, b, narrow0()));
        g.remove_counter(5, 4);
        g.set_kind(5, 4, 6);
        assert!(!g.direct(a, b, narrow0()));
        g.set_kind(5, 4, 0);
        assert!(g.direct(a, b, narrow0()));
    }

    /// SlotLocation's call (`Direct(1, 1)` at 0x00760766): neither a creature stamp nor the placeable counter blocks the
    /// line from the formation spot to the controlled creature.
    #[test]
    fn direct_0x00a626f0_as_slot_location_asks_it_minds_neither_stamps_nor_the_counter() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        g.set_kind(5, 5, 6);
        assert!(g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), true, true));
    }

    /// `CanWalkStraight` (0x00A4BB80) steps t by half a cell over the line's 3D length (z in the sum, 0x00A4BBDA-0x00A4BC08)
    /// but moves each sample half a cell along the line's unit on the ground (z cleared, 0x00A4BC76): a line 2 m long on
    /// the ground climbing 3 m is sampled about 3.6 m along the ground, so a wall 1 m past its end refuses it, and the
    /// same line level does not reach the wall.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_climbing_line_is_sampled_past_its_end_by_its_3d_length() {
        let mut g = make(vec![0u8; 100], 10);
        let (from, to) = (Vec2::new(0.75, 2.75), Vec2::new(2.75, 2.75));
        g.set_kind(5, 7, 8);
        assert!(g.direct_flagged(from.extend(0.0), to.extend(0.0), narrow0(), false, false));
        assert!(!g.direct_flagged(from.extend(0.0), to.extend(3.0), narrow0(), false, false));
        assert!(
            !g.direct_flagged(from.extend(3.0), to.extend(0.0), narrow0(), false, false),
            "a drop as a climb"
        );
    }

    /// `CanWalkStraight` (0x00A4BB80) of ends one above the other: the length is the height (2 m, t steps by 1/8), and the
    /// ground direction of no length is `Vector3::Normalized`'s (1, 0, 0) (0x00451A30), so the nine samples walk 2 m
    /// along +x from the start; level, the same ends are one sample.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_vertical_line_samples_along_plus_x() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(1.75, 2.75);
        g.set_kind(5, 6, 8);
        assert!(!g.direct_flagged(p.extend(0.0), p.extend(2.0), narrow0(), false, false));
        assert!(g.direct_flagged(p.extend(0.0), p.extend(0.0), narrow0(), false, false));
        g.set_kind(5, 6, 0);
        g.set_kind(5, 0, 8);
        assert!(
            g.direct_flagged(p.extend(0.0), p.extend(2.0), narrow0(), false, false),
            "nothing toward -x"
        );
    }

    /// `CanWalkStraight` (0x00A4BB80) of a line of no length: one sample, the start's cell (the step 0.25 / 0 is infinite,
    /// t over 1 after it): its own cell blocked fails, a wall two cells off is never reached.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_line_of_no_length_is_one_sample() {
        let mut g = make(vec![0u8; 100], 10);
        let p = g.centre(5, 5);
        g.set_kind(5, 7, 8);
        assert!(g.direct_flagged(p, p, narrow0(), false, false));
        g.set_kind(5, 5, 8);
        assert!(!g.direct_flagged(p, p, narrow0(), false, false));
    }

    /// `CanWalkStraight` (0x00A4BB80): kind 7 and kinds 8 and up block a cell for a mover of any class and size and with
    /// either flag (0x00A4BD5B-0x00A4BD61).
    #[test]
    fn can_walk_straight_0x00a4bb80_walls_block_any_mover_with_any_flags() {
        let movers = [
            narrow0(),
            Mover { class: 1, ..narrow0() },
            Mover { size: 1.0, ..narrow0() },
        ];
        for kind in [7u8, 8, 9, 15] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(5, 1), g.centre(5, 8));
            g.set_kind(5, 4, kind);
            for m in movers {
                for (flag_a, ignore) in [(false, false), (false, true), (true, false), (true, true)] {
                    assert!(
                        !g.direct_flagged(a, b, m, flag_a, ignore),
                        "kind {kind}, class {}, size {}, flags {flag_a} {ignore}",
                        m.class,
                        m.size
                    );
                }
            }
        }
    }

    /// `CanWalkStraight` (0x00A4BB80, 0x00A4BD63-0x00A4BD91): kind 6 blocks a class 0 mover (+0xC0 zero) and kind 5 any
    /// other, each only with flag A clear; the other class's stamp never blocks.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_stamp_blocks_only_its_class_and_only_without_flag_a() {
        let class1 = Mover { class: 1, ..narrow0() };
        for kind in [5u8, 6] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(5, 1), g.centre(5, 8));
            g.set_kind(5, 4, kind);
            for m in [narrow0(), class1] {
                for flag_a in [false, true] {
                    let blocks = !flag_a && ((kind == 6 && m.class == 0) || (kind == 5 && m.class != 0));
                    assert_eq!(
                        g.direct_flagged(a, b, m, flag_a, true),
                        !blocks,
                        "kind {kind}, class {}, flag A {flag_a}",
                        m.class
                    );
                }
            }
        }
    }

    /// `CanWalkStraight` (0x00A4BC3B-0x00A4BC44): a mover is wide only for a size strictly over the grid's cell; one the
    /// cell's size, or of no size (NaN), is narrow and passes a pocket a wide one is refused by.
    #[test]
    fn can_walk_straight_0x00a4bb80_wide_is_a_size_strictly_over_the_cell() {
        let mut g = make(vec![0u8; 100], 10);
        let spot = g.centre(5, 5);
        let near = spot + Vec3::new(0.1, 0.0, 0.0);
        g.set_kind(4, 4, 7);
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        let sized = |size: f32| Mover { size, ..narrow0() };
        assert!(g.direct_flagged(spot, near, sized(g.cell), false, true));
        assert!(g.direct_flagged(spot, near, sized(f32::NAN), false, true));
        assert!(!g.direct_flagged(spot, near, sized(f32::from_bits(g.cell.to_bits() + 1)), false, true));
    }

    /// `CanWalkStraight` (0x00A4BCD8-0x00A4BD10, 0x00A4BDAF): the nine counters are zeroed once for the whole line, so walls
    /// on one side for its first half and on the other for its second fill both halves of the ring, and it passes; the
    /// first half's wall alone is one side and refuses it.
    #[test]
    fn can_walk_straight_0x00a4bb80_counts_neighbours_over_the_whole_line() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1), g.centre(5, 8));
        for c in 0..5 {
            g.set_kind(4, c, 8);
        }
        assert!(!g.direct_flagged(a, b, narrow0(), false, false));
        for c in 5..10 {
            g.set_kind(6, c, 8);
        }
        assert!(g.direct_flagged(a, b, narrow0(), false, false));
    }

    /// `CanWalkStraight` (0x00A4BDF1-0x00A4BE01): a sample off the grid fails the line, `CellHeightDifference` answering
    /// [`INFINITY_CELL_HEIGHT`] there, which is over [`STEP_HEIGHT`].
    #[test]
    fn can_walk_straight_0x00a4bb80_a_sample_off_the_grid_fails() {
        let g = make(vec![0u8; 100], 10);
        assert!(g.height_difference((5, 9), (5, 10)) > STEP_HEIGHT);
        let (a, inside, beyond) = (g.centre(5, 5), g.centre(5, 8), g.centre(5, 12));
        assert!(g.direct_flagged(a, inside, narrow0(), true, true));
        assert!(!g.direct_flagged(a, beyond, narrow0(), true, true));
    }

    /// `CanWalkStraight` (0x00A4BD28-0x00A4BD39): `CellCounter` is asked of each sample's own cell alone, not of the 3 by 3
    /// about it: placeables' counters all along the rows beside the line do not refuse it, one on the line does.
    #[test]
    fn can_walk_straight_0x00a4bb80_the_counter_is_asked_of_the_samples_own_cell_only() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1), g.centre(5, 8));
        for c in 0..10 {
            g.add_counter(4, c);
            g.add_counter(6, c);
        }
        assert!(g.direct_flagged(a, b, narrow0(), false, false));
        g.add_counter(5, 4);
        assert!(!g.direct_flagged(a, b, narrow0(), false, false), "a sample's own cell");
        assert!(g.direct_flagged(a, b, narrow0(), false, true));
    }

    /// Fixture: the counter of a cell two traps counted.
    const BOTH_COUNTED: u8 = 2;
    /// Fixture: a trap placeable's id.
    const TRAP: u32 = 7;
    /// Fixture: a second trap's id.
    const OTHER_TRAP: u32 = 8;
    /// Fixture: a trap whose state has no patch.
    const PATCHLESS_TRAP: u32 = 9;
    /// Fixture: where a trap stands, over [`TRAP_CELL`] of the ten by ten grid of half-metre cells.
    const TRAP_AT: Vec2 = Vec2::new(2.0, 2.0);
    /// Fixture: the grid cell (row, column) a one-cell patch at [`TRAP_AT`] covers.
    const TRAP_CELL: (i32, i32) = (4, 4);
    /// Fixture: a place away from [`TRAP_AT`], over another cell.
    const AWAY: Vec2 = Vec2::new(7.0, 7.0);
    /// Fixture: the test grid's bytes.
    const TRAP_GRID_CELLS: usize = 100;
    /// Fixture: the test grid's row length.
    const TRAP_GRID_COLUMNS: i32 = 10;

    /// `UnstampTrapPatch` (0x0074E640) takes the count off where the placeable is now (0x0074E65C), not where it was
    /// counted, and unconditionally (0x0074E664): a sprung trap undetected takes a second count off a shared cell.
    #[test]
    fn unstamp_trap_patch_lifts_at_the_current_place_and_unconditionally() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.uncount_trap(TRAP, Some(&patch), AWAY, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1, "the counted cell keeps its count");
        // Counted, sprung, then undetected: two removals; another trap's count on the cell goes with the second.
        g.count_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), BOTH_COUNTED);
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert!(g.trap_detected(OTHER_TRAP), "a spring leaves the flag");
        g.uncount_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        // A state with no patch: the flag is applied, nothing counted or lifted (0x0074E64D).
        g.count_trap(PATCHLESS_TRAP, None, TRAP_AT, Vec2::Y);
        assert!(g.trap_detected(PATCHLESS_TRAP));
        g.uncount_trap(PATCHLESS_TRAP, None, TRAP_AT, Vec2::Y);
        assert!(!g.trap_detected(PATCHLESS_TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): force clear and the flag unchanged (0x0074FBDF, JZ 0x0074FC07) does
    /// nothing, for a set flag and for 0 alike.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_does_nothing_for_an_unchanged_flag() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
        assert_eq!(g.trap_detected_value(TRAP), 1);
        // 0 on a trap never set: another trap's count under it is left.
        g.for_script_set_trap_detected(OTHER_TRAP, 0, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): a flag changed to anything but 0 is kept (0x0074FBE7) and the patch
    /// stamped once (CALL 0x0074E5E0) at the placeable's place and facing.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_stamps_a_set_flag() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&one_cell_patch()), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert_eq!(g.trap_detected_value(TRAP), 1);
        assert!(g.trap_detected(TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): a flag changed to 0 is kept and the patch unstamped (CALL 0x0074E640)
    /// where the placeable is now, not where it was stamped.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_unstamps_a_cleared_flag_where_the_trap_is_now() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(OTHER_TRAP, 1, false, Some(&patch), AWAY, Vec2::Y);
        g.for_script_set_trap_detected(TRAP, 0, false, Some(&patch), AWAY, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1, "the stamped cell keeps its count");
        let away = g.cell_of(AWAY);
        assert_eq!(
            g.placeable_counter(away.0, away.1),
            0,
            "the cell under it now loses one"
        );
        assert_eq!(g.trap_detected_value(TRAP), 0);
        assert!(!g.trap_detected(TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0) compares the whole int (0x0074FBDF CMP dword): 1 then 3 stamps twice.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_stamps_again_for_another_set_value() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(TRAP, 3, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 2);
        assert_eq!(g.trap_detected_value(TRAP), 3);
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0) with force (the byte at [ESP+8], JNZ 0x0074FBE7) skips the change test: an
    /// unchanged set flag stamps again, an unchanged 0 unstamps again.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_forced_applies_an_unchanged_flag() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(TRAP, 1, true, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 2);
        g.for_script_set_trap_detected(OTHER_TRAP, 0, true, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        g.for_script_set_trap_detected(OTHER_TRAP, 0, true, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
    }

    /// `RestoreState` (0x007500D0) passes force 1: a set flag the grid already holds is counted again on its patch.
    #[test]
    fn restore_state_counts_a_set_flag_again() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.restore_state(TRAP, 1, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), BOTH_COUNTED);
        assert_eq!(g.trap_detected_value(TRAP), 1);
    }

    /// `RestoreState` with a flag of 0 lifts its current patch (0x0074FC02) though nothing changed: another trap's count
    /// on the cell goes, and a cell at 0 stays at 0.
    #[test]
    fn restore_state_lifts_an_undetected_placeables_cells() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.count_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.restore_state(TRAP, 0, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        assert!(g.trap_detected(OTHER_TRAP));
        assert!(!g.trap_detected(TRAP));
        g.restore_state(PATCHLESS_TRAP, 0, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
    }

    /// The flag applied is the placeable's own and is kept (0x0074FBE7): the unforced set of the same value after does
    /// nothing; another value acts.
    #[test]
    fn restore_state_keeps_the_flag_it_applies() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.restore_state(TRAP, 3, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.trap_detected_value(TRAP), 3);
        g.for_script_set_trap_detected(TRAP, 3, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        g.for_script_set_trap_detected(TRAP, 0, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
    }

    /// The restore stamps and lifts where the placeable is now (+0x120 at 0x0074E614 and 0x0074E674), not where a count
    /// was made: a detected trap that moved is counted at its new cell, and an undetected one lifts the cell under it alone.
    #[test]
    fn restore_state_acts_at_the_current_place() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        let moved = Vec2::new(1.0, 1.0);
        let (mr, mc) = (2, 2);
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.restore_state(TRAP, 1, Some(&patch), moved, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert_eq!(g.placeable_counter(mr, mc), 1);
        g.restore_state(OTHER_TRAP, 0, Some(&patch), moved, Vec2::Y);
        assert_eq!(g.placeable_counter(mr, mc), 0);
        assert_eq!(g.placeable_counter(r, c), 1);
    }

    /// A state with no patch (0x0074E5E0, 0x0074E640): restored, the flag is applied and no cell moves.
    #[test]
    fn restore_state_with_no_patch_applies_the_flag_alone() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.count_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.restore_state(PATCHLESS_TRAP, 1, None, TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
        assert_eq!(g.trap_detected_value(PATCHLESS_TRAP), 1);
        g.restore_state(PATCHLESS_TRAP, 0, None, TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert!(!g.trap_detected(PATCHLESS_TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0) keeps the flag (0x0074FBE7) before the stamp, so a state with no patch
    /// (0x0074E5FC) still has it set: the same flag again with a patch now is no change and stamps nothing, and the
    /// clear takes off what the patch then covers.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_keeps_the_flag_with_no_patch() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(PATCHLESS_TRAP, 1, false, None, TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        assert_eq!(g.trap_detected_value(PATCHLESS_TRAP), 1);
        g.for_script_set_trap_detected(PATCHLESS_TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        g.for_script_set_trap_detected(OTHER_TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(PATCHLESS_TRAP, 0, false, None, TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1, "no patch, nothing taken off");
        assert!(!g.trap_detected(PATCHLESS_TRAP));
    }

    /// `UnstampTrapPatch` (0x0074E640): a state with no patch (0x0074E64D, 0x0074E65C, 0x0074E662) changes nothing, a count
    /// another trap made under it included.
    #[test]
    fn unstamp_trap_patch_0x0074e640_with_no_patch_changes_nothing() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        g.count_trap(OTHER_TRAP, Some(&one_cell_patch()), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.spring_trap(None, TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
    }

    /// `UnstampTrapPatch` (0x0074E640) over `RemovePlaceableCounter` (0x00A49110): the count goes no lower than 0 and the
    /// cell's kind, bits 0-3, is left as it is.
    #[test]
    fn unstamp_trap_patch_0x0074e640_floors_the_count_and_keeps_the_kind() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let (r, c) = TRAP_CELL;
        let patch = one_cell_patch();
        g.set_kind(r, c, 6);
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (0, 6));
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (0, 6), "no lower than 0");
    }

    /// `StampPlaceablePatch` (0x00A46E60) mode 1, as 0x0074E640 calls it: each patch cell's point is turned from +y to the
    /// facing and moved to the place, and the grid cell RowOfPoint/ColumnOfPoint read there (0x00A49410, 0x00A49440) loses
    /// one. A 2 by 1 patch faced +x runs along -y from the place, not along +x.
    #[test]
    fn unstamp_trap_patch_0x0074e640_takes_off_the_cells_under_the_turned_patch() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        // The patch's cell points (0.25, 0.25) and (0.75, 0.25) turned to +x are (0.25, -0.25) and (0.25, -0.75).
        let turned = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.75)),
        ];
        let unturned = g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25));
        assert!(!turned.contains(&unturned));
        for (r, c) in turned.into_iter().chain([unturned]) {
            g.add_counter(r, c);
        }
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::X);
        for (r, c) in turned {
            assert_eq!(g.placeable_counter(r, c), 0, "({r}, {c})");
        }
        assert_eq!(
            g.placeable_counter(unturned.0, unturned.1),
            1,
            "the unturned cell keeps its count"
        );
    }

    /// `StampPlaceablePatch` (0x00A46E60) mode 1 takes one off for each patch cell: two patch cells over one grid cell take
    /// two off it, as the count put two on.
    #[test]
    fn unstamp_trap_patch_0x0074e640_patch_cells_sharing_a_grid_cell_each_take_one() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        // Two quarter-metre patch cells, their points (0.125, 0.125) and (0.375, 0.125), both in one half-metre grid cell.
        let fine = WalkPatch {
            columns: 2,
            rows: 1,
            cell: 0.25,
            base: Vec2::ZERO,
            padding: 0.125,
            cells: vec![1, 1],
        };
        let cell = g.point_cell(TRAP_AT + Vec2::new(0.125, 0.125));
        assert_eq!(g.point_cell(TRAP_AT + Vec2::new(0.375, 0.125)), cell);
        g.count_trap(TRAP, Some(&fine), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 2, "one a patch cell");
        g.add_counter(cell.0, cell.1);
        g.spring_trap(Some(&fine), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 1, "two off, the third count left");
    }

    /// `StampTrapPatch` (0x0074E5E0) calls `StampPlaceablePatch` (0x00A46E60) with mode 0 (PUSH 0 at 0x0074E604):
    /// `AddPlaceableCounter` (0x00A490B0) adds one to every grid cell under the patch's rectangle. What the patch holds
    /// there (a 0 byte or no byte at all) and the level cell's kind (a wall, off the grid) don't matter, and the kind is
    /// left unchanged.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_counts_every_cell_and_keeps_the_kind() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        // A 2 by 2 patch holding one byte, a 0: the other three cells have none.
        let patch = WalkPatch {
            columns: 2,
            rows: 2,
            cells: vec![0],
            ..one_cell_patch()
        };
        let cells = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.75)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.75)),
        ];
        let kinds = [0u8, 6, 8, OFF_GRID];
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            g.set_kind(r, c, kind);
        }
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (1, kind), "({r}, {c})");
        }
    }

    /// `StampTrapPatch` (0x0074E5E0) hands `StampPlaceablePatch` the placeable's position (+0x120) and orientation (+0x130).
    /// Each patch cell's point is turned from +y to the facing and moved to the position, so a 2 by 1 patch faced +x
    /// counts along -y from the position, not along +x.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_counts_the_cells_under_the_turned_patch() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        // The patch's cell points (0.25, 0.25) and (0.75, 0.25) turned to +x are (0.25, -0.25) and (0.25, -0.75).
        let turned = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.75)),
        ];
        let unturned = g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25));
        assert!(!turned.contains(&unturned));
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::X);
        for (r, c) in turned {
            assert_eq!(g.placeable_counter(r, c), 1, "({r}, {c})");
        }
        assert_eq!(
            g.placeable_counter(unturned.0, unturned.1),
            0,
            "the unturned cell is not counted"
        );
        // The same patch elsewhere on the grid is counted where it now stands.
        let elsewhere = Vec2::new(3.5, 3.5);
        let away = g.point_cell(elsewhere + Vec2::new(0.25, -0.25));
        assert!(!turned.contains(&away));
        g.count_trap(OTHER_TRAP, Some(&patch), elsewhere, Vec2::X);
        assert_eq!(g.placeable_counter(away.0, away.1), 1);
    }

    /// `StampPlaceablePatch` (0x00A46E60) in mode 0 adds one for each patch cell. When several patch cells fall in one
    /// grid cell, each adds one, and `AddPlaceableCounter` (0x00A490B0) stops the count at 3.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_patch_cells_sharing_a_grid_cell_each_count_to_three() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        // Two quarter-metre patch cells, their points (0.125, 0.125) and (0.375, 0.125), both in one half-metre grid cell.
        let pair = WalkPatch {
            columns: 2,
            rows: 1,
            cell: 0.25,
            base: Vec2::ZERO,
            padding: 0.125,
            cells: vec![1, 1],
        };
        let cell = g.point_cell(TRAP_AT + Vec2::new(0.125, 0.125));
        assert_eq!(g.point_cell(TRAP_AT + Vec2::new(0.375, 0.125)), cell);
        g.count_trap(TRAP, Some(&pair), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 2);
        // Four patch cells in the one grid cell: 3, not 4.
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let four = WalkPatch {
            rows: 2,
            cells: vec![1; 4],
            ..pair
        };
        assert_eq!(g.point_cell(TRAP_AT + Vec2::new(0.375, 0.375)), cell);
        g.count_trap(TRAP, Some(&four), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 3);
    }

    /// `StampTrapPatch` (0x0074E5E0) with no patch for the state (the bounds test at 0x0074E5ED, the null tests at
    /// 0x0074E5FC and 0x0074E602) does not call `StampPlaceablePatch`, so the grid is left untouched.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_with_no_patch_changes_nothing() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        g.count_trap(OTHER_TRAP, Some(&one_cell_patch()), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.count_trap(PATCHLESS_TRAP, None, TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
    }

    /// `StampPlaceablePatch` (0x00A46E60) in mode 1 (`RemovePlaceableCounter` 0x00A49110 at 0x00A46F7D) takes one off
    /// every grid cell under the patch's rectangle (columns +0x20 by rows +0x24). A patch with no bytes and level cells
    /// of any kind are handled alike, and each kind is left unchanged.
    #[test]
    fn stamp_placeable_patch_0x00a46e60_mode_1_takes_one_off_every_cell() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            rows: 2,
            cells: Vec::new(),
            ..one_cell_patch()
        };
        let cells = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.75)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.75)),
        ];
        let kinds = [0u8, 6, 8, OFF_GRID];
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            g.set_kind(r, c, kind);
            g.add_counter(r, c);
            g.add_counter(r, c);
        }
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (1, kind), "({r}, {c})");
        }
    }

    /// `StampPlaceablePatch` (0x00A46E60) leaves a grid with no rows or no columns alone (0x00A46E96, 0x00A46EA0) in either
    /// mode.
    #[test]
    fn stamp_placeable_patch_0x00a46e60_leaves_a_grid_with_no_cells_alone() {
        let mut g = make(Vec::new(), 0);
        let patch = one_cell_patch();
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&make(Vec::new(), 0)));
    }

    /// `StampPlaceablePatch` (0x00A46E60): a patch cell whose point lands past the grid's last row or column changes no
    /// cell, while the patch's other cells are counted.
    #[test]
    fn stamp_placeable_patch_0x00a46e60_counts_nothing_past_the_grid() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        // At (4.5, 4.5) the patch's points are (4.75, 4.75), in the last cell, and (5.25, 4.75), past the last column.
        let at = Vec2::new(4.5, 4.5);
        let inside = g.point_cell(at + Vec2::new(0.25, 0.25));
        let past = g.point_cell(at + Vec2::new(0.75, 0.25));
        assert!(past.1 >= TRAP_GRID_COLUMNS);
        g.count_trap(TRAP, Some(&patch), at, Vec2::Y);
        assert_eq!(g.placeable_counter(inside.0, inside.1), 1);
        let counted = (0..TRAP_GRID_COLUMNS)
            .flat_map(|r| (0..TRAP_GRID_COLUMNS).map(move |c| (r, c)))
            .filter(|&(r, c)| g.placeable_counter(r, c) > 0)
            .count();
        assert_eq!(counted, 1);
    }

    #[test]
    fn the_straight_walk_minds_class_stamps_counters_and_height() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let class1 = Mover {
            size: 0.5,
            class: 1,
            budget: None,
        };
        assert!(g.direct(a, b, class0));
        // A stamp of 6 on the line: minded by class 0, not by class 1; 5 the other way.
        g.set_kind(5, 4, 6);
        assert!(!g.direct(a, b, class0) && g.direct(a, b, class1));
        g.set_kind(5, 4, 5);
        assert!(g.direct(a, b, class0) && !g.direct(a, b, class1));
        g.set_kind(5, 4, 0);
        // The placeable counter of a sample's cell (bits 4 and 5).
        g.bytes[5 * 10 + 4] |= 0x10;
        assert!(!g.direct(a, b, class0));
        g.bytes[5 * 10 + 4] &= 0x0F;
        // A wide mover fails on any blocked neighbour. A narrow one fails on a lone blocked neighbour
        // (four unblocked in a row round the ring while some are blocked: a wall's side is refused) and
        // passes where no four are in a row (a pocket).
        let spot = g.centre(5, 5).xy();
        let near = spot + Vec2::new(0.1, 0.0);
        g.set_kind(4, 4, 7);
        assert!(!g.direct(spot, near, class0));
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        assert!(g.direct(spot, near, class0));
        assert!(!g.direct(
            spot,
            near,
            Mover {
                size: 0.8,
                class: 0,
                budget: None
            }
        ));
        for r in 4..7 {
            for c in 3..8 {
                g.set_kind(r, c, 0);
            }
        }
        g.set_kind(4, 4, 7);
        for c in 0..10 {
            g.set_kind(4, c, 7);
        }
        assert!(!g.direct(a, b, class0));
        // A height step over 0.5 m between samples.
        let mut h = make(vec![0u8; 100], 10);
        h.height_unit = 1.0;
        Arc::make_mut(&mut h.heights)[5 * 10 + 4] = 1;
        assert!(!h.direct(a, b, class0));
        // The class's stamp costs the search, and the other class's does not.
        let mut s = make(vec![0u8; 100], 10);
        s.set_kind(5, 4, 6);
        assert!(s.step_cost((5, 4), false, class0, true, (0, 0)) > s.step_cost((5, 4), false, class1, true, (0, 0)));
    }

    #[test]
    fn the_straight_walk_refuses_walls_on_one_side_and_passes_between_walls_and_in_the_open() {
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let line = |g: &WalkGrid| g.direct(g.centre(5, 1).xy(), g.centre(5, 8).xy(), class0);
        let mut g = make(vec![0u8; 100], 10);
        assert!(line(&g));
        // A wall along one side: refused, though no single sample's ring would have said so by the line's end.
        for c in 0..10 {
            g.set_kind(4, c, 8);
        }
        assert!(!line(&g));
        // Walls on both sides: the counts fill both halves of the ring, and the line passes.
        for c in 0..10 {
            g.set_kind(6, c, 8);
        }
        assert!(line(&g));
        // A line whose own cell is blocked fails at once.
        g.set_kind(5, 3, 8);
        assert!(!line(&g));
    }

    #[test]
    fn a_sample_cell_is_trunc_of_the_offset_over_the_cell_plus_a_half() {
        let g = make(vec![0u8; 100], 10);
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        // Local (-0.2, -0.2) truncates to cell (0, 0), as the exe's does, where a floor gives (-1, -1): a
        // blocked cell (0, 0) is the sample's own.
        let mut h = make(vec![0u8; 100], 10);
        h.set_kind(0, 0, 8);
        let p = g.base + Vec2::new(-0.2, -0.2);
        assert!(!h.direct(p, p, class0));
        // The same point with the cell clear is open.
        assert!(g.direct(p, p, class0));
    }

    #[test]
    fn the_safe_location_search_is_the_centre_then_square_rings_in_the_engines_order() {
        let step = 0.5;
        let ring = WalkGrid::ring(Vec2::ZERO, 0.5, step);
        // Along the bottom and top at each x, then up the sides from one step above the bottom.
        assert_eq!(ring[0], Vec2::new(-0.5, -0.5));
        assert_eq!(ring[1], Vec2::new(-0.5, 0.5));
        assert_eq!(ring[2], Vec2::new(0.0, -0.5));
        assert_eq!(ring[3], Vec2::new(0.0, 0.5));
        assert_eq!(ring[4], Vec2::new(0.5, -0.5));
        assert_eq!(ring[5], Vec2::new(0.5, 0.5));
        assert_eq!(ring[6], Vec2::new(-0.5, 0.0));
        assert_eq!(ring[7], Vec2::new(0.5, 0.0));
        assert_eq!(ring.len(), 8);
        // The centre first; the nearest ring next, ties to the low-y row; none past the radius.
        let mut g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(10, 10).xy();
        let m = Mover::default();
        assert_eq!(g.get_safe_location(at, 0.0, SEARCH_REACH, m, None), Some(at));
        for r in 8..=12 {
            for c in 8..=12 {
                g.set_kind(r, c, 8);
            }
        }
        // The blocked box reaches 1.25 m and a cell of 0.5 m more by IsFree's reach: the first free
        // ring point is on a ring over 1 m out, on the low-y side.
        let found = g
            .get_safe_location(at, 0.0, SEARCH_REACH, m, None)
            .expect("free ground past the box");
        assert!(g.is_free(found, m.stamp_radius()));
        assert!(found.y <= at.y, "ties go to the low-y row");
        let off = found - at;
        assert!(off.x.abs().max(off.y.abs()) > 1.0);
        assert_eq!(g.get_safe_location(at, 0.0, SHORT_REACH, m, None), None);
        // A min radius skips the centre and the rings under it.
        let free = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let p = free.get_safe_location(at, SHORT_REACH, SEARCH_REACH, m, None).unwrap();
        let off = p - at;
        assert_eq!(off.x.abs().max(off.y.abs()), 1.0);
    }

    /// Fixture: a test grid's side in cells.
    const GRID_SIDE: i32 = 20;
    /// Fixture: the cell a test searches about, in row and column.
    const CENTRE_CELL: i32 = 10;
    /// Fixture: its cells.
    const GRID_CELLS: usize = (GRID_SIDE * GRID_SIDE) as usize;
    /// Fixture: how far a test's search goes, m.
    const SEARCH_REACH: f32 = 5.0;
    /// Fixture: a short reach, and the least radius of a search that skips the centre, m.
    const SHORT_REACH: f32 = 1.0;
    /// Fixture: how far out along x a test's reach ray starts to pass candidates.
    const REACH_FROM_X: f32 = 0.9;
    /// Fixture: the least radius the ring search starts at.
    const RINGS_FROM: f32 = SHORT_REACH;
    /// Fixture: the furthest it goes.
    const RINGS_TO: f32 = SEARCH_REACH;
    /// Fixture: the fan search's reach.
    const FAN_REACH: f32 = SHORT_REACH;

    /// Every point GetSafeLocation (0x0073E370) asks IsLocationSafe's ray about, in its order, with the answer `ray` gives.
    fn safe_asks(
        g: &WalkGrid,
        at: Vec2,
        min_radius: f32,
        max_radius: f32,
        ray: &dyn Fn(Vec2) -> bool,
    ) -> (Option<Vec2>, Vec<Vec2>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let found = g.get_safe_location_with(
            at,
            min_radius,
            max_radius,
            Mover::default().stamp_radius(),
            None,
            &|p| {
                asked.borrow_mut().push(p);
                ray(p)
            },
        );
        (found, asked.into_inner())
    }

    /// The Chebyshev distance of a point from another, the ring it is on.
    fn ring_of(p: Vec2, at: Vec2) -> f32 {
        let off = p - at;
        off.x.abs().max(off.y.abs())
    }

    /// GetSafeLocation (0x0073E370) tries the point itself first only with a minimum radius of exactly 0 (0x0073E3C6..0x0073E3D0),
    /// and a safe point is the answer at once (0x0073E3E5); with a minimum radius it is never asked about.
    #[test]
    fn get_safe_location_0x0073e370_tries_the_point_only_at_a_minimum_radius_of_0() {
        let g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        let (found, asked) = safe_asks(&g, at, 0.0, SEARCH_REACH, &|_| true);
        assert_eq!(found, Some(at));
        assert_eq!(asked, [at]);
        let (found, asked) = safe_asks(&g, at, 0.5, SEARCH_REACH, &|_| true);
        assert!(!asked.contains(&at));
        assert_eq!(ring_of(found.expect("open ground"), at), 0.5);
    }

    /// With a step (half a cell, 0x0073E4A8) of 0 GetSafeLocation searches no ring (0x0073E4BC..0x0073E4D9): only the point
    /// itself is asked about.
    #[test]
    fn get_safe_location_0x0073e370_with_no_step_searches_no_ring() {
        let mut g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        g.cell = 0.0;
        let (found, asked) = safe_asks(&g, at, 0.0, SEARCH_REACH, &|_| false);
        assert_eq!(found, None);
        assert_eq!(asked, [at]);
    }

    /// The rings start at the minimum radius where it is over 0, else at a step (0x0073E4DC..0x0073E4F4), and grow by a step
    /// while the radius is at most the maximum (0x0073E503, 0x0073E73D): at a 0.25 m step to 1 m, 0.25, 0.5, 0.75 and 1 (the
    /// last, equal, taken); from 0.6 m, 0.6 and 0.85 alone.
    #[test]
    fn get_safe_location_0x0073e370_rings_grow_by_a_step_up_to_the_max_radius() {
        let g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        let rings = |min: f32| {
            let mut out: Vec<f32> = Vec::new();
            for p in safe_asks(&g, at, min, 1.0, &|_| false)
                .1
                .into_iter()
                .filter(|&p| p != at)
            {
                let r = ring_of(p, at);
                if out.last().is_none_or(|&l| (l - r).abs() > 1e-4) {
                    out.push(r);
                }
            }
            out
        };
        let close = |a: Vec<f32>, b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        assert!(close(rings(0.0), &[0.25, 0.5, 0.75, 1.0]), "{:?}", rings(0.0));
        assert!(close(rings(0.6), &[0.6, 0.85]), "{:?}", rings(0.6));
    }

    /// A ring at r is walked along x from x - r to x + r, both ends taken (`JNP` at 0x0073E62B loops on equal), bottom then
    /// top at each x; then up the sides from one step above the bottom to one below the top, both taken (0x0073E723), left
    /// then right (0x0073E512..0x0073E723).
    #[test]
    fn get_safe_location_0x0073e370_walks_each_ring_bottom_and_top_then_the_sides() {
        let g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        let (_, asked) = safe_asks(&g, at, 0.5, 0.5, &|_| false);
        let mut want = Vec::new();
        for dx in [-0.5, -0.25, 0.0, 0.25, 0.5] {
            want.push(at + Vec2::new(dx, -0.5));
            want.push(at + Vec2::new(dx, 0.5));
        }
        for dy in [-0.25, 0.0, 0.25] {
            want.push(at + Vec2::new(-0.5, dy));
            want.push(at + Vec2::new(0.5, dy));
        }
        assert_eq!(asked, want);
    }

    /// A ring point is taken when IsLocationSafe passes and then, under the reachable flag, the segment from the point is
    /// clear (0x0073E58A then 0x0073E5A8): the segment is asked only of a safe candidate, one it refuses is passed over, and
    /// the first that passes both ends the search.
    #[test]
    fn get_safe_location_0x0073e370_takes_the_first_candidate_safe_and_reachable() {
        let g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        let (_, ring) = safe_asks(&g, at, 0.5, 0.5, &|_| false);
        let (asked, reached) = (std::cell::Cell::new(0), std::cell::RefCell::new(Vec::new()));
        let reach = |p: Vec2| {
            reached.borrow_mut().push(p);
            reached.borrow().len() >= 2
        };
        let found = g.get_safe_location_with(at, 0.5, 0.5, Mover::default().stamp_radius(), Some(&reach), &|_| {
            asked.set(asked.get() + 1);
            asked.get() >= 3
        });
        assert_eq!(found, Some(ring[3]));
        assert_eq!(asked.get(), 4, "nothing is asked after the winner");
        assert_eq!(
            *reached.borrow(),
            [ring[2], ring[3]],
            "the segment only of the safe ones"
        );
    }

    /// A ring point taken is the answer (0x0073E75B); where no ring within the maximum holds one, nothing (0x0073E750).
    #[test]
    fn get_safe_location_0x0073e370_answers_the_ring_point_or_nothing() {
        let g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        let wanted = at + Vec2::new(0.75, 0.0);
        let only = |p: Vec2| p.distance(wanted) < 1e-4;
        let (found, _) = safe_asks(&g, at, 0.0, 1.0, &only);
        assert_near(found.expect("the one safe point"), wanted);
        assert_eq!(safe_asks(&g, at, 0.0, 0.5, &only).0, None);
    }

    /// `CCArea::IsSegmentClearExceptMover` 0x0067CFA0 with its creatures-excluded flag, from GetSafeLocation's reachable flag
    /// (0x0073E59D) and the fan search (0x0073E1CD): a candidate whose ray from the point is blocked is passed over, the first
    /// one reachable wins; the fan search's candidates are asked the same.
    #[test]
    fn the_reach_ray_decides_which_candidate_the_searches_take() {
        let g = make(vec![0u8; GRID_CELLS], GRID_SIDE);
        let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
        let m = Mover::default();
        let beyond = |p: Vec2| p.x - at.x > REACH_FROM_X;
        let found = g
            .get_safe_location(at, RINGS_FROM, RINGS_TO, m, Some(&beyond))
            .expect("reachable ground");
        assert!(beyond(found));
        assert_eq!(g.get_safe_location(at, RINGS_FROM, RINGS_TO, m, Some(&|_| false)), None);
        let mut rng = Randoms::default();
        assert!(
            g.fan_search_with(at, Vec2::X, FAN_REACH, m, &mut rng, &|_| true, &|_| true)
                .is_some()
        );
        assert_eq!(
            g.fan_search_with(at, Vec2::X, FAN_REACH, m, &mut rng, &|_| true, &|_| false),
            None
        );
    }

    /// A strip of `n` second-level blocks, each 2 by 2 first-level blocks of 4 cells (8 by 8 cells), a grid of 8n by 8
    /// cells. Each second-level block has two entrances, 0 for the upper chain of the strip and 1 for the lower, and
    /// edges to the same entrance of the blocks either side. The first level is two rows of 2n blocks, an entrance
    /// each, chained along its row (the upper's entrances' parent 0, the lower's 1), with a link between the rows at
    /// either end only. The upper chain's first-level entrances are on cells of kind 6, which cost a step onto them
    /// (twice the block side more), so where the first level is free to choose it takes the lower chain.
    fn strip(n: i32) -> WalkGrid {
        let columns = 8 * n;
        let mut g = make(Vec::new(), 0);
        (g.columns, g.rows) = (columns, 8);
        g.bytes = vec![0u8; (columns * 8) as usize];
        g.heights = Arc::new(vec![0; (columns * 8) as usize]);
        let wide = 2 * n;
        let block = |c: i32, r: i32| (c + wide * r) as u32;
        let first: Vec<Vec<Entrance>> = (0..2 * wide)
            .map(|b| {
                let (c, r) = (b % wide, b / wide);
                let mut edges = Vec::new();
                if c > 0 {
                    edges.push((block(c - 1, r), 0u8));
                }
                if c + 1 < wide {
                    edges.push((block(c + 1, r), 0u8));
                }
                if c == 0 || c == wide - 1 {
                    edges.push((block(c, 1 - r), 0u8));
                }
                let (row, column) = (4 * r + 1, 4 * c + 2);
                if r == 0 && c > 0 && c < wide - 1 {
                    g.bytes[(row * columns + column) as usize] = 6;
                }
                vec![Entrance {
                    column,
                    row,
                    edges,
                    parent: r,
                }]
            })
            .collect();
        let second: Vec<Vec<Entrance>> = (0..n as u32)
            .map(|k| {
                (0..2u8)
                    .map(|e| {
                        let edges = [k.checked_sub(1), (k + 1 < n as u32).then_some(k + 1)]
                            .into_iter()
                            .flatten()
                            .map(|b| (b, e))
                            .collect();
                        Entrance {
                            column: 8 * k as i32 + 4,
                            row: 4 * e as i32 + 1,
                            edges,
                            parent: -1,
                        }
                    })
                    .collect()
            })
            .collect();
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells: 4,
                columns: wide,
                rows: 2,
                blocks: first,
            },
            GridLevel {
                block_cells: 8,
                columns: n,
                rows: 1,
                blocks: second,
            },
        ]);
        g
    }

    /// Fixture: a grid of two levels, the first 4 blocks by 2 (super blocks 2 by 1: blocks 0, 1, 4 and 5 under super
    /// block 0, 2, 3, 6 and 7 under 1). Block 0's entrance 0 has edges to `edges`; each block's entrances have the
    /// parent bytes `parents[block]`.
    fn successors_grid(edges: Vec<(u32, u8)>, parents: [&[i32]; 8]) -> WalkGrid {
        let mut g = make(vec![0u8; 256], 16);
        let entrance = |parent: i32, edges: Vec<(u32, u8)>| Entrance {
            column: 1,
            row: 1,
            edges,
            parent,
        };
        let mut first: Vec<Vec<Entrance>> = parents
            .iter()
            .map(|ps| ps.iter().map(|&p| entrance(p, Vec::new())).collect())
            .collect();
        first[0].insert(0, entrance(0, edges));
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells: 4,
                columns: 4,
                rows: 2,
                blocks: first,
            },
            GridLevel {
                block_cells: 8,
                columns: 2,
                rows: 1,
                blocks: vec![vec![entrance(-1, Vec::new()); 2]; 2],
            },
        ]);
        g
    }

    /// `GetSuccessors` (0x00A45F20): with no route mask every neighbour is a successor, in the order of the entrance's
    /// edges (0x00A45FA4, 0x00A460DF on).
    #[test]
    fn get_successors_0x00a45f20_without_a_mask_keeps_every_neighbour_in_order() {
        let edges = vec![(5, 1), (1, 0), (2, 0), (4, 0)];
        let g = successors_grid(edges.clone(), [&[], &[3], &[7], &[], &[9], &[0, 4], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), edges);
    }

    /// 0x00A45F20: on a grid of one level (no parents, 0x00A45FD7) a mask filters nothing.
    #[test]
    fn get_successors_0x00a45f20_on_one_level_ignores_the_mask() {
        let edges = vec![(1, 0), (2, 0)];
        let mut g = successors_grid(edges.clone(), [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.get_successors((0, 0), Some(&HashMap::new())), edges);
    }

    /// 0x00A45F20: with a mask on two levels a neighbour is kept only when its parent block's word has its parent
    /// entrance's bit (0x00A46070); a super block with no bits keeps none.
    #[test]
    fn get_successors_0x00a45f20_keeps_a_neighbour_whose_parent_bit_is_set() {
        let g = successors_grid(
            vec![(1, 0), (1, 1), (2, 0)],
            [&[], &[0, 1], &[1], &[], &[], &[], &[], &[]],
        );
        // Super block 0, entrance 1: (1, 1) is kept, (1, 0) under entrance 0 is not; (2, 0) is under super block 1,
        // which has no word.
        let mask = HashMap::from([(0, 1 << 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 1)]);
        // Super block 1 with entrance 1's bit as well: (2, 0) too.
        let mask = HashMap::from([(0, 1 << 1), (1, 1 << 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 1), (2, 0)]);
        // An empty mask on two levels keeps nothing.
        assert_eq!(g.get_successors((0, 0), Some(&HashMap::new())), Vec::<(u32, u8)>::new());
    }

    /// 0x00A45F20 shifts 1 by the parent byte with SHL (0x00A4606E), the count taken mod 32: parents 1 and 33 share a
    /// bit, and the byte 0xFF (DAOLib's -1) tests bit 31.
    #[test]
    fn get_successors_0x00a45f20_takes_the_parent_entrance_mod_32() {
        let g = successors_grid(
            vec![(1, 0), (1, 1), (1, 2)],
            [&[], &[33, -1, 2], &[], &[], &[], &[], &[], &[]],
        );
        let mask = HashMap::from([(0, (1 << 1) | (1 << 31))]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0), (1, 1)]);
    }

    /// 0x00A45F20 over `ParentBlock` (0x00A49D10): the four first-level blocks under a super block, (column / 2) +
    /// ((columns + 1) / 2) (row / 2), share its word; the blocks beside them are another's.
    #[test]
    fn get_successors_0x00a45f20_reads_the_word_of_the_block_under_its_parent() {
        let g = successors_grid(
            vec![(1, 0), (4, 0), (5, 0), (2, 0), (3, 0), (6, 0)],
            [&[], &[0], &[0], &[0], &[0], &[0], &[0], &[]],
        );
        let mask = HashMap::from([(0, 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0), (4, 0), (5, 0)]);
        let mask = HashMap::from([(1, 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(2, 0), (3, 0), (6, 0)]);
    }

    /// A grid whose first level is `columns` by `rows` blocks, each with one entrance of parent byte 0, block 0's having
    /// an edge to every block's in order; with a second level `second_columns` wide when `second_columns` is some. The
    /// first-level blocks `ParentBlock` (0x00A49D10) puts under `parent`, read through `GetSuccessors` (0x00A45F20): with
    /// the route mask holding bit 0 for `parent` alone, a neighbour is kept exactly when its parent block is `parent`.
    fn children_of(columns: i32, rows: i32, second_columns: Option<i32>, parent: u32) -> Vec<u32> {
        let mut g = make(vec![0u8; 256], 16);
        let count = (columns * rows) as u32;
        let entrance = |edges: Vec<(u32, u8)>| Entrance {
            column: 1,
            row: 1,
            edges,
            parent: 0,
        };
        let mut first: Vec<Vec<Entrance>> = (0..count).map(|_| vec![entrance(Vec::new())]).collect();
        first[0][0].edges = (0..count).map(|b| (b, 0)).collect();
        let mut levels = vec![GridLevel {
            block_cells: 4,
            columns,
            rows,
            blocks: first,
        }];
        if let Some(second_columns) = second_columns {
            levels.push(GridLevel {
                block_cells: 8,
                columns: second_columns,
                rows: (rows + 1) / 2,
                blocks: Vec::new(),
            });
        }
        g.levels = Arc::new(levels);
        let mask = HashMap::from([(parent, 1)]);
        g.get_successors((0, 0), Some(&mask))
            .into_iter()
            .map(|(b, _)| b)
            .collect()
    }

    /// 0x00A49D10-0x00A49D31: on a grid of one level there is no parent block, and `GetSuccessors` keeps every
    /// neighbour whatever the mask; with a second level the same mask, a word for no other block, drops those it
    /// does not name.
    #[test]
    fn parent_block_0x00a49d10_one_level_has_no_parent() {
        assert_eq!(children_of(4, 2, None, 99), (0..8).collect::<Vec<u32>>());
        assert_eq!(children_of(4, 2, Some(2), 99), Vec::<u32>::new());
    }

    /// 0x00A49D34-0x00A49D63: column / 2 + ((columns + 1) / 2) * (row / 2), the 2 by 2 blocks at an even column and
    /// row under one parent.
    #[test]
    fn parent_block_0x00a49d10_two_by_two_blocks_share_a_parent() {
        assert_eq!(children_of(4, 4, Some(2), 0), vec![0, 1, 4, 5]);
        assert_eq!(children_of(4, 4, Some(2), 1), vec![2, 3, 6, 7]);
        assert_eq!(children_of(4, 4, Some(2), 2), vec![8, 9, 12, 13]);
        assert_eq!(children_of(4, 4, Some(2), 3), vec![10, 11, 14, 15]);
    }

    /// 0x00A49D44-0x00A49D53: the parents' width is the first level's columns halved rounding up, (3 + 1) / 2 = 2, not
    /// the second level's own count (here 1): the odd last column is a parent column alone, and the next pair of rows'
    /// parents follow on from it.
    #[test]
    fn parent_block_0x00a49d10_width_is_the_first_levels_columns_halved_up() {
        assert_eq!(children_of(3, 4, Some(1), 0), vec![0, 1, 3, 4]);
        assert_eq!(children_of(3, 4, Some(1), 1), vec![2, 5]);
        assert_eq!(children_of(3, 4, Some(1), 2), vec![6, 7, 9, 10]);
        assert_eq!(children_of(3, 4, Some(1), 3), vec![8, 11]);
    }

    /// 0x00A45F20 appends the kept neighbours in the order of the edges, the dropped ones leaving no gap.
    #[test]
    fn get_successors_0x00a45f20_keeps_the_edges_order_among_the_kept() {
        let g = successors_grid(
            vec![(5, 0), (2, 0), (1, 0), (3, 0), (4, 0)],
            [&[], &[0], &[0], &[0], &[0], &[0], &[], &[]],
        );
        let mask = HashMap::from([(0, 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(5, 0), (1, 0), (4, 0)]);
    }

    /// The points of RequestPath's calls run to the end between two cells' middles ([`WalkGrid::find_route`]).
    fn route_points(g: &WalkGrid, from: (i32, i32), to: (i32, i32)) -> Option<Vec<Vec3>> {
        g.find_route(
            g.centre(from.0, from.1).xy(),
            g.centre(to.0, to.1).xy(),
            Mover::default(),
        )
        .map(|t| t.points)
    }

    /// `RestoreEntrancePlaces` (0x00A4A339-0x00A4A36E): after a search the entrances whose places its ends overwrote
    /// (0x00A4A840) are at their own again, so a later search between other cells finds what it finds on a grid no
    /// search has run on.
    #[test]
    fn restore_entrance_places_0x00a4a260_a_later_search_sees_the_own_places() {
        let (g, fresh) = (strip(8), strip(8));
        assert!(route_points(&g, (1, 1), (1, 8 * 8 - 3)).is_some());
        assert_eq!(route_points(&g, (2, 6), (2, 40)), route_points(&fresh, (2, 6), (2, 40)));
    }

    /// 0x00A4A2B2 and 0x00A4A399: newest first, so an entrance overwritten by search after search ends with its own
    /// place: the same search again answers the same, and a different one after them answers as on a fresh grid.
    #[test]
    fn restore_entrance_places_0x00a4a260_overwritten_again_ends_with_its_own() {
        let (g, fresh) = (strip(8), strip(8));
        let first = route_points(&g, (1, 1), (1, 8 * 8 - 3));
        assert_eq!(route_points(&g, (1, 1), (1, 8 * 8 - 3)), first);
        assert_eq!(route_points(&g, (1, 2), (2, 30)), route_points(&fresh, (1, 2), (2, 30)));
    }

    /// 0x00A4A270-0x00A4A290: nothing overwritten is left; a search with no coarse plan (both ends in one block) leaves
    /// every level as it was.
    #[test]
    fn restore_entrance_places_0x00a4a260_leaves_nothing_overwritten() {
        let g = strip(8);
        let before = format!("{:?}", g.levels);
        assert!(route_points(&g, (1, 1), (2, 2)).is_some());
        assert_eq!(format!("{:?}", g.levels), before);
    }

    /// 0x00A4A36E, its one store: only the overwritten places are put back; every entrance's cell, edges and parent
    /// byte on both levels are what they were before the searches.
    #[test]
    fn restore_entrance_places_0x00a4a260_touches_only_the_places() {
        let g = strip(8);
        let before = format!("{:?}", g.levels);
        route_points(&g, (1, 1), (1, 8 * 8 - 3));
        route_points(&g, (5, 2), (1, 50));
        assert_eq!(format!("{:?}", g.levels), before);
        assert_eq!(g.parent_entrance(0, 0), Some(0));
        assert_eq!(g.super_entrance_cell(0, 0), (1, 4));
    }

    /// Every second-level entrance's place as `SuperEntranceCell` (0x00A49F70) gives it.
    fn super_places(g: &WalkGrid) -> Vec<(i32, i32)> {
        (0..g.levels[1].blocks.len() as u32)
            .flat_map(|b| (0..g.levels[1].blocks[b as usize].len() as u8).map(move |k| (b, k)))
            .map(|(b, k)| g.super_entrance_cell(b, k))
            .collect()
    }

    /// `RestoreSuperEntrancePlaces` (0x00A4A489-0x00A4A4BE): after a search whose second level ran (the ends' parents
    /// differ), the super entrances its start and goal moved (0x00A4A8E0) are at their own places again, and a later
    /// search finds what it finds on a grid no search has run on.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_a_later_search_sees_the_own_places() {
        let (g, fresh) = (strip(8), strip(8));
        let before = super_places(&g);
        assert!(route_points(&g, (1, 3), (1, 8 * 8 - 5)).is_some());
        assert_eq!(super_places(&g), before);
        assert_eq!(
            route_points(&g, (2, 10), (2, 50)),
            route_points(&fresh, (2, 10), (2, 50))
        );
    }

    /// 0x00A4A402 and 0x00A4A4E9: newest first, so a super entrance moved by search after search ends with its own
    /// place: the same long search again answers the same, and another after them as on a fresh grid.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_moved_again_ends_with_its_own() {
        let (g, fresh) = (strip(8), strip(8));
        let first = route_points(&g, (1, 3), (1, 8 * 8 - 5));
        assert_eq!(route_points(&g, (1, 3), (1, 8 * 8 - 5)), first);
        assert_eq!(route_points(&g, (1, 60), (1, 2)), route_points(&fresh, (1, 60), (1, 2)));
        assert_eq!(super_places(&g), super_places(&fresh));
    }

    /// 0x00A4A3C0-0x00A4A3E0: no moved super place is left, and a search whose second level does not run (both ends
    /// under one super block) moves none.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_leaves_nothing_moved() {
        let g = strip(8);
        let before = super_places(&g);
        assert!(route_points(&g, (1, 1), (1, 6)).is_some());
        assert_eq!(super_places(&g), before);
        assert!(route_points(&g, (1, 1), (1, 8 * 8 - 3)).is_some());
        assert_eq!(super_places(&g), before);
    }

    /// 0x00A4A4BE, its one store: only the moved super places are put back; the first level's places (+0x4C's stack,
    /// 0x00A4A260), and every entrance's edges and parent byte, are what they were.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_touches_only_the_super_places() {
        let g = strip(8);
        let before = format!("{:?}", g.levels);
        route_points(&g, (1, 3), (1, 8 * 8 - 5));
        assert_eq!(format!("{:?}", g.levels), before);
        assert_eq!(g.parent_entrance(1, 0), Some(0));
        assert_eq!(g.super_entrance_cell(1, 1), (5, 12));
    }

    /// A grid of two levels: the first `columns` by `rows` blocks, block b's entrances with the parent bytes
    /// `parents[b]` (none past its end); the second `second_columns` wide, its blocks with no entrances.
    fn child_grid(columns: i32, rows: i32, second_columns: i32, parents: &[&[i32]]) -> WalkGrid {
        let mut g = make(vec![0u8; 100], 10);
        let entrance = |parent: i32| Entrance {
            column: 1,
            row: 1,
            edges: Vec::new(),
            parent,
        };
        let first = (0..(columns * rows) as usize)
            .map(|b| {
                parents
                    .get(b)
                    .map_or(Vec::new(), |ps| ps.iter().copied().map(entrance).collect())
            })
            .collect();
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells: 4,
                columns,
                rows,
                blocks: first,
            },
            GridLevel {
                block_cells: 8,
                columns: second_columns,
                rows: (rows + 1) / 2,
                blocks: Vec::new(),
            },
        ]);
        g
    }

    /// `FindChildEntrance` (0x00A4A0A7-0x00A4A13C): the children top left, bottom left, top right, bottom right (blocks
    /// 0, 4, 1, 5 under super block 0 of a 4-wide level), each's entrances in order, the first whose parent byte is the
    /// super entrance; none matching any child is -1, -1 (0x00A4A14F).
    #[test]
    fn find_child_entrance_0x00a4a080_takes_the_first_match_in_child_order() {
        let g = child_grid(4, 2, 2, &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]]);
        assert_eq!(g.find_child_entrance((0, 0), 0), Some((4, 1)));
        assert_eq!(g.find_child_entrance((0, 1), 0), Some((1, 1)));
        assert_eq!(g.find_child_entrance((0, 2), 0), Some((0, 0)));
        assert_eq!(g.find_child_entrance((0, 3), 0), Some((4, 0)));
        assert_eq!(g.find_child_entrance((0, 4), 0), None);
    }

    /// 0x00A4A089-0x00A4A0C4: the base is 2 * (columns * (block / wide) + block % wide), `wide` the first level's 3
    /// columns halved up, 2, not the second level's own count (1 here): super block 2's children are 6, 9, 7 and 10.
    #[test]
    fn find_child_entrance_0x00a4a080_base_is_the_first_levels_columns_halved_up() {
        let mut parents: Vec<&[i32]> = vec![&[]; 12];
        parents[9] = &[0];
        let g = child_grid(3, 4, 1, &parents);
        assert_eq!(g.find_child_entrance((2, 0), 0), Some((9, 0)));
        assert_eq!(g.find_child_entrance((1, 0), 0), None);
    }

    /// 0x00A4A124-0x00A4A12D: the match is `ParentEntrance`'s unsigned byte against the super entrance, so an entrance
    /// with no parent (0xFF) is super entrance 255's; on a grid of one level `ParentEntrance` is -1 and none matches.
    #[test]
    fn find_child_entrance_0x00a4a080_matches_the_parent_byte() {
        let mut g = child_grid(4, 2, 2, &[&[-1, 0]]);
        assert_eq!(g.find_child_entrance((0, NO_PARENT_ENTRANCE), 0), Some((0, 0)));
        assert_eq!(g.find_child_entrance((0, 0), 0), Some((0, 1)));
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.find_child_entrance((0, 0), 0), None);
    }

    /// 0x00A4A120-0x00A4A13C: a block's entrances are tried from index 0 up, and the first with the super entrance for
    /// its parent is the answer, whichever later ones have it too.
    #[test]
    fn find_child_entrance_0x00a4a080_takes_the_blocks_first_matching_entrance() {
        let g = child_grid(4, 2, 2, &[&[5, 7, 6, 7, 7]]);
        assert_eq!(g.find_child_entrance((0, 7), 0), Some((0, 1)));
        assert_eq!(g.find_child_entrance((0, 6), 0), Some((0, 2)));
    }

    /// 0x00A4A14F-0x00A4A160: no entrance of the four children with the super entrance for its parent is -1, -1, here
    /// none: the children empty, or with other parents, or the match under another super block (block 2, super block 1's).
    #[test]
    fn find_child_entrance_0x00a4a080_no_match_is_none() {
        let g = child_grid(4, 2, 2, &[&[1], &[], &[0], &[], &[2, 3], &[]]);
        assert_eq!(g.find_child_entrance((0, 0), 0), None);
        assert_eq!(g.find_child_entrance((1, 0), 0), Some((2, 0)));
        let empty = child_grid(4, 2, 2, &[]);
        assert_eq!(empty.find_child_entrance((0, 0), 0), None);
    }

    /// 0x00A4A100-0x00A4A117: a candidate is the raw index base + offset. Under super block 1 of a 3-wide level (base 2)
    /// they are 2, 5, 3 and 6: block 3 is the next row's first, and is tried; a block at or past columns * rows has no
    /// entrances (`EntranceCount` 0x00A49CC0 answers -1) and is passed over.
    #[test]
    fn find_child_entrance_0x00a4a080_candidates_are_raw_indices_and_off_the_level_has_none() {
        let two_rows = child_grid(3, 2, 2, &[&[], &[], &[], &[4]]);
        assert_eq!(two_rows.find_child_entrance((1, 4), 0), Some((3, 0)));
        let one_row = child_grid(3, 1, 2, &[&[], &[], &[4]]);
        assert_eq!(one_row.find_child_entrance((1, 4), 0), Some((2, 0)));
        assert_eq!(one_row.find_child_entrance((1, 0), 0), None);
    }

    /// A 32 by 32 grid of two levels: the first `columns` by 2 blocks of `block_cells` cells, the second
    /// `second_columns` by 1 blocks of `second_cells`, each second-level block with the entrances at `places`
    /// ((column, row) each) and none in the others.
    fn super_grid(
        columns: i32,
        block_cells: i32,
        second_columns: i32,
        second_cells: i32,
        places: &[&[(i32, i32)]],
    ) -> WalkGrid {
        let mut g = make(vec![0u8; 32 * 32], 32);
        let entrance = |(column, row): (i32, i32)| Entrance {
            column,
            row,
            edges: Vec::new(),
            parent: -1,
        };
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells,
                columns,
                rows: 2,
                blocks: vec![Vec::new(); (columns * 2) as usize],
            },
            GridLevel {
                block_cells: second_cells,
                columns: second_columns,
                rows: 1,
                blocks: places
                    .iter()
                    .map(|ps| ps.iter().copied().map(entrance).collect())
                    .collect(),
            },
        ]);
        g
    }

    /// `SuperEntranceCell` (0x00A49FEE-0x00A4A079): the entrance's place, the column its first out and the row its
    /// second, here (row, column); and the place is the super block's corner plus the sixteenths along each axis, the
    /// column from the high nibble and the row from the low (block 3 of a 2-wide level: its corner row 8, column 8).
    #[test]
    fn super_entrance_cell_0x00a49f70_answers_the_entrances_place() {
        let g = super_grid(4, 4, 2, 8, &[&[], &[(11, 2), (13, 5)]]);
        assert_eq!(g.super_entrance_cell(1, 0), (2, 11));
        assert_eq!(g.super_entrance_cell(1, 1), (5, 13));
        assert_eq!(g.super_block_corner(3), Some((8, 8, 8)));
        assert_eq!(g.super_place(3, (13, 10)), (13, 10));
        assert_eq!(g.super_place(3, (10, 13)), (10, 13));
    }

    /// 0x00A49FB1-0x00A49FC5 and the IDIV at 0x00A4A02A: the super blocks are (first columns + 1) / 2 wide, 2 for 3
    /// columns, not the second level's own count (here 1): block 1 is the top row's second, block 2 the next row's
    /// first.
    #[test]
    fn super_entrance_cell_0x00a49f70_width_is_the_first_levels_columns_halved_up() {
        let g = super_grid(3, 4, 1, 8, &[&[]]);
        assert_eq!(g.super_block_corner(1), Some((0, 8, 8)));
        assert_eq!(g.super_block_corner(2), Some((8, 0, 8)));
    }

    /// 0x00A4A03D-0x00A4A070: the side is `SuperBlockCells` (0x00A49CB0), twice the first level's block cells (5 here,
    /// so 10), not the second level's own (7).
    #[test]
    fn super_entrance_cell_0x00a49f70_side_is_super_block_cells() {
        let g = super_grid(4, 5, 2, 7, &[&[]]);
        assert_eq!(g.super_block_cells(), 10);
        assert_eq!(g.super_block_corner(1), Some((0, 10, 10)));
    }

    /// 0x00A4A045-0x00A4A04B and 0x00A4A062-0x00A4A068: side times nibble over 16, truncated. On a side of 10, a cell 3
    /// in is the sixteenth 4, read back as 40 / 16 = 2; one 9 in is 14, 140 / 16 = 8, short of where it was.
    #[test]
    fn super_entrance_cell_0x00a49f70_truncates_the_sixteenths() {
        let g = super_grid(4, 5, 2, 10, &[&[]]);
        assert_eq!(g.super_place(0, (3, 3)), (2, 2));
        assert_eq!(g.super_place(0, (9, 9)), (8, 8));
    }

    /// 0x00A49F7A-0x00A49FAD: a block whose index past the first level's is at or past the offsets' count gives (0, 0):
    /// one past the second level, and every block on a grid of one level.
    #[test]
    fn super_entrance_cell_0x00a49f70_block_past_the_level_is_zero() {
        let mut g = super_grid(4, 4, 2, 8, &[&[(3, 4)], &[(11, 2)]]);
        assert_eq!(g.super_entrance_cell(2, 0), (0, 0));
        assert_eq!(g.super_entrance_cell(0, 0), (4, 3));
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.super_entrance_cell(0, 0), (0, 0));
    }

    /// `MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670) takes the `to` node's place from `SuperEntranceCell`:
    /// the column its first out and the row its second, so the cell its penalty reads is (row 2, column 11), not the
    /// transposed (11, 2). A kind 8 there adds twice `SuperBlockCells` to the 8 cells' straight step.
    #[test]
    fn super_entrance_cell_0x00a49f70_is_the_place_cost_reads() {
        let mut g = super_grid(4, 4, 2, 8, &[&[], &[(11, 2)]]);
        g.bytes[2 * 32 + 11] = 8;
        let to = g.super_entrance_cell(1, 0);
        let side = (g.super_block_cells() * 2) as f32;
        assert_eq!(g.map_super_abstraction_cost((2, 3), to, false), 8.0 + side);
    }

    /// `ParentEntrance` (0x00A49F2A-0x00A49F54): on a grid of two levels, an entrance's parent byte, the index of the
    /// second-level entrance over it within its parent block.
    #[test]
    fn parent_entrance_0x00a49f00_answers_the_entrances_parent_byte() {
        let g = successors_grid(Vec::new(), [&[], &[3], &[7], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(0, 0), Some(0));
        assert_eq!(g.parent_entrance(1, 0), Some(3));
        assert_eq!(g.parent_entrance(2, 0), Some(7));
    }

    /// 0x00A49F54: the byte is read unsigned (MOVZX), so an entrance with no parent (-1) answers 0xFF, not -1, and a
    /// byte of 128 or more stays as it is.
    #[test]
    fn parent_entrance_0x00a49f00_reads_the_byte_unsigned() {
        let g = successors_grid(Vec::new(), [&[], &[-1], &[200], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(1, 0), Some(NO_PARENT_ENTRANCE));
        assert_eq!(g.parent_entrance(2, 0), Some(200));
    }

    /// 0x00A49F04-0x00A49F0A: block -1 answers -1 with nothing read.
    #[test]
    fn parent_entrance_0x00a49f00_block_minus_one_has_none() {
        let g = successors_grid(Vec::new(), [&[], &[3], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(u32::MAX, 0), None);
    }

    /// 0x00A49F0C-0x00A49F28: on a grid whose blocks are only the first level's there is no parent byte, -1.
    #[test]
    fn parent_entrance_0x00a49f00_one_level_has_none() {
        let mut g = successors_grid(Vec::new(), [&[], &[3], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(1, 0), Some(3));
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.parent_entrance(1, 0), None);
        assert_eq!(g.parent_entrance(0, 0), None);
    }

    /// 0x00A49F2B-0x00A49F3C: the byte at the block's offset - k - 1 is entrance k's own: two entrances of a block
    /// answer their own bytes, and the same k in another block answers that block's.
    #[test]
    fn parent_entrance_0x00a49f00_each_entrance_has_its_own_byte() {
        let g = successors_grid(Vec::new(), [&[], &[], &[], &[], &[9], &[0, 4], &[], &[]]);
        assert_eq!(g.parent_entrance(5, 0), Some(0));
        assert_eq!(g.parent_entrance(5, 1), Some(4));
        assert_eq!(g.parent_entrance(4, 0), Some(9));
    }

    /// `GetSuccessors` (0x00A45F20) tests the mask with `ParentEntrance`'s byte: a neighbour with no parent answers
    /// 0xFF, whose shift is taken mod 32 (0x00A4606E), so it is kept by bit 31 of its parent block's word and by no
    /// other.
    #[test]
    fn parent_entrance_0x00a49f00_no_parent_is_bit_31_of_the_route_mask() {
        let g = successors_grid(vec![(1, 0)], [&[], &[-1], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(
            g.get_successors((0, 0), Some(&HashMap::from([(0, 1u32 << 31)]))),
            vec![(1, 0)]
        );
        assert_eq!(
            g.get_successors((0, 0), Some(&HashMap::from([(0, !(1u32 << 31))]))),
            Vec::new()
        );
    }

    /// 0x00A45F20 over `Neighbours` (0x00A4AB80): a block at or past columns x rows (0x00A4ABA9), or an entrance at or
    /// past its block's count (0x00A4ABD6), has no neighbours, so no successors, with a mask or without.
    #[test]
    fn get_successors_0x00a45f20_of_a_node_off_the_level_has_none() {
        let g = successors_grid(vec![(1, 0)], [&[], &[0], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0)]);
        assert_eq!(g.get_successors((8, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((0, 1), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((2, 0), None), Vec::<(u32, u8)>::new());
        let mask = HashMap::from([(0, 1)]);
        assert_eq!(g.get_successors((8, 0), Some(&mask)), Vec::<(u32, u8)>::new());
    }

    /// `Neighbours` (0x00A4AB8F) empties its output before it fills it: the neighbours of a node with none, asked after
    /// those of a node with some, are none.
    #[test]
    fn neighbours_0x00a4ab80_answers_only_the_nodes_own() {
        let g = successors_grid(vec![(1, 0), (4, 0)], [&[], &[0], &[], &[], &[0], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0), (4, 0)]);
        assert_eq!(g.get_successors((1, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0), (4, 0)]);
    }

    /// 0x00A4AB9A (`JL`) and 0x00A4ABA9 (`JGE` columns * rows): a block below 0 (-1, as an unsigned index u32::MAX) or
    /// at or past the level's 4 * 2 blocks has no neighbours; block 0 has its own.
    #[test]
    fn neighbours_0x00a4ab80_a_block_off_the_level_has_none() {
        let g = successors_grid(vec![(1, 0)], [&[], &[0], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0)]);
        assert_eq!(g.get_successors((8, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((9, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((u32::MAX, 0), None), Vec::<(u32, u8)>::new());
    }

    /// 0x00A4ABCA-0x00A4ABD6: an entrance at or past its block's count (the byte at +2 of the block's record) has no
    /// neighbours: block 0 has two, so entrance 1 is on the level and 2 and 255 are not.
    #[test]
    fn neighbours_0x00a4ab80_an_entrance_past_its_blocks_count_has_none() {
        let mut g = successors_grid(vec![(1, 0)], [&[0], &[0], &[], &[], &[], &[], &[], &[]]);
        let mut levels = (*g.levels).clone();
        levels[0].blocks[0][1].edges = vec![(4, 0)];
        g.levels = Arc::new(levels);
        assert_eq!(g.get_successors((0, 1), None), vec![(4, 0)]);
        assert_eq!(g.get_successors((0, 2), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((0, 255), None), Vec::<(u32, u8)>::new());
    }

    /// 0x00A4AD03-0x00A4AD12: one neighbour an edge, from EdgesBegin to EdgesEnd in their stored order, the same block
    /// twice where two edges lead to it.
    #[test]
    fn neighbours_0x00a4ab80_one_neighbour_an_edge_in_order() {
        let edges = vec![(5, 0), (1, 1), (4, 0), (1, 0)];
        let g = successors_grid(edges.clone(), [&[], &[0, 0], &[], &[], &[0], &[0], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), edges);
    }

    /// The jump table at 0x00A4AC6F: the neighbour's block is the node's offset by the edge's direction, here from
    /// block 0 of a 4-wide level the right (+1), the down (+columns) and the down-right (+columns + 1) ones, each kept
    /// as the block it names.
    #[test]
    fn neighbours_0x00a4ab80_the_direction_names_the_neighbouring_block() {
        let columns = 4;
        let (right, down, down_right) = (1u32, columns, columns + 1);
        let g = successors_grid(
            vec![(right, 0), (down, 0), (down_right, 0)],
            [&[], &[0], &[], &[], &[0], &[0], &[], &[]],
        );
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0), (4, 0), (5, 0)]);
    }

    /// 0x00A4AC54 (`AND CL, 0x1F`): the neighbour's entrance is the edge byte's low five bits, up to 31: an edge to
    /// entrance 31 of a block of 32 is that entrance.
    #[test]
    fn neighbours_0x00a4ab80_the_entrance_is_five_bits_up_to_31() {
        let parents = [0; 32];
        let g = successors_grid(vec![(1, 31), (1, 0)], [&[], &parents, &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 31), (1, 0)]);
    }

    /// `SetRouteMask` (0x00A464D0) with 0x00A45F20: the route's super nodes set the bit `entrance & 31` of their
    /// block's word, so a route through super entrance 33 lets in a neighbour whose parent entrance is 1.
    #[test]
    fn set_route_mask_0x00a464d0_sets_the_bits_get_successors_tests() {
        assert_eq!(
            WalkGrid::set_route_mask(&[(0, 33), (0, 2), (1, 0)]),
            HashMap::from([(0, 0b110), (1, 1)])
        );
        let g = successors_grid(vec![(1, 0), (1, 1)], [&[], &[1, 3], &[], &[], &[], &[], &[], &[]]);
        let mask = WalkGrid::set_route_mask(&[(0, 33)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0)]);
    }

    /// `SetRouteMask` (0x00A464D0): each node sets `1 << entrance` in its block's word (0x00A46560-0x00A4656F).
    #[test]
    fn set_route_mask_0x00a464d0_sets_the_entrance_bit_in_the_blocks_word() {
        assert_eq!(WalkGrid::set_route_mask(&[(3, 0)]), HashMap::from([(3, 1)]));
        assert_eq!(WalkGrid::set_route_mask(&[(1, 5)]), HashMap::from([(1, 1 << 5)]));
        assert_eq!(WalkGrid::set_route_mask(&[(0, 31)]), HashMap::from([(0, 1 << 31)]));
    }

    /// 0x00A46568: `SHL EAX, CL` takes the count mod 32, so entrance 32 is bit 0, 33 bit 1 and 255 bit 31.
    #[test]
    fn set_route_mask_0x00a464d0_takes_the_entrance_mod_32() {
        assert_eq!(WalkGrid::set_route_mask(&[(0, 32)]), HashMap::from([(0, 1)]));
        assert_eq!(WalkGrid::set_route_mask(&[(0, 33)]), HashMap::from([(0, 1 << 1)]));
        assert_eq!(WalkGrid::set_route_mask(&[(0, 255)]), HashMap::from([(0, 1 << 31)]));
    }

    /// 0x00A4656F ORs: the nodes of one block gather in its word, a repeated bit stays one bit, other blocks keep their own.
    #[test]
    fn set_route_mask_0x00a464d0_gathers_a_blocks_nodes_in_one_word() {
        assert_eq!(
            WalkGrid::set_route_mask(&[(0, 0), (2, 3), (0, 4), (0, 4), (2, 1)]),
            HashMap::from([(0, 0b1_0001), (2, 0b1010)])
        );
    }

    /// 0x00A464DE and 0x00A464F0: the mask is cleared and zero-filled, so a block off the route has no bit, and the first
    /// level's successors (0x00A45F20) let in no neighbour under it.
    #[test]
    fn set_route_mask_0x00a464d0_leaves_a_block_off_the_route_empty() {
        let mask = WalkGrid::set_route_mask(&[(0, 0)]);
        assert_eq!(mask.get(&1).copied().unwrap_or(0), 0);
        // Block 1 is under super block 0, block 2 under super block 1; both neighbours have parent entrance 0.
        let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0)]);
    }

    /// 0x00A464DE: each call starts from a cleared mask; a bit of an earlier route is not in a later one's.
    #[test]
    fn set_route_mask_0x00a464d0_replaces_the_earlier_mask() {
        let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        let first = WalkGrid::set_route_mask(&[(0, 0), (1, 0)]);
        assert_eq!(g.get_successors((0, 0), Some(&first)), vec![(1, 0), (2, 0)]);
        let second = WalkGrid::set_route_mask(&[(1, 0)]);
        assert_eq!(second, HashMap::from([(1, 1)]));
        assert_eq!(g.get_successors((0, 0), Some(&second)), vec![(2, 0)]);
    }

    /// 0x00A46504: an empty route skips the loop, a mask with no bits, which on two levels lets in no neighbour.
    #[test]
    fn set_route_mask_0x00a464d0_of_an_empty_route_has_no_bits() {
        let mask = WalkGrid::set_route_mask(&[]);
        assert!(mask.values().all(|w| *w == 0));
        let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), Vec::<(u32, u8)>::new());
    }

    #[test]
    fn an_entrances_parent_is_the_second_level_block_over_it_and_its_entrance_there() {
        let g = strip(4);
        assert_eq!(g.super_node((block_at(&g, 5, 0), 0)), Some((2, 0)));
        assert_eq!(g.super_node((block_at(&g, 5, 1), 0)), Some((2, 1)));
        // A grid of one level has no parents.
        assert_eq!(make(vec![0u8; 100], 10).super_node((0, 0)), None);
    }

    /// `OverrideSuperEntrancePlace` (0x00A4A8E0) keeps each sixteenth's low four bits (0x00A4A9D8): a cell off its super block
    /// wraps round it, no clamp to the edge.
    #[test]
    fn override_super_entrance_place_masks_the_sixteenths() {
        /// Fixture: the strip's second-level blocks.
        const BLOCKS: i32 = 4;
        /// Fixture: the second level's block 1, spanning columns 8..16 and rows 0..8: a sixteenth is half a cell.
        const BLOCK: u32 = 1;
        /// Fixture: a cell inside it, kept where it is.
        const INSIDE: (i32, i32) = (3, 12);
        /// Fixture: column 16, 16 sixteenths in: the nibble wraps to 0, the block's left edge (column 8).
        const PAST: (i32, i32) = (3, 16);
        /// Fixture: where [`PAST`] is placed.
        const PAST_PLACE: (i32, i32) = (3, 8);
        /// Fixture: column 7, two sixteenths left of it: -2 & 0xF = 14, column 15.
        const BEFORE: (i32, i32) = (3, 7);
        /// Fixture: where [`BEFORE`] is placed.
        const BEFORE_PLACE: (i32, i32) = (3, 15);
        let g = strip(BLOCKS);
        assert_eq!(g.super_place(BLOCK, INSIDE), INSIDE);
        assert_eq!(g.super_place(BLOCK, PAST), PAST_PLACE);
        assert_eq!(g.super_place(BLOCK, BEFORE), BEFORE_PLACE);
    }

    /// `OverrideSuperEntrancePlace` (0x00A4A9D4-0x00A4A9DE): the column's sixteenth is the high nibble and the row's the
    /// low, each read back on its own axis. On a side of 10, (row 3, column 9) is the sixteenths 4 and 14, read back
    /// as row 2 and column 8, not transposed.
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_column_high_row_low() {
        let g = super_grid(4, 5, 2, 10, &[&[]]);
        assert_eq!(g.super_place(0, (3, 9)), (2, 8));
        assert_eq!(g.super_place(0, (9, 3)), (8, 2));
    }

    /// `_ftol2_sse` (0x00A4A98C, 0x00A4A9AA) truncates 16 * (cell - corner) / side toward zero: on a side of 10 a column
    /// two left of block 1's edge (column 10) is -3.2, so -3, whose low four bits 13 read back as column 18; flooring
    /// to -4 would give 17.
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_truncates_toward_zero() {
        let g = super_grid(4, 5, 2, 10, &[&[]]);
        assert_eq!(g.super_place(1, (3, 8)), (2, 18));
    }

    /// 0x00A4A940-0x00A4A998: the corner takes the super blocks' width as the first level's columns halved up (2 for
    /// 3, not the second level's 1, which would put block 2 at row 16) and the side twice the first level's block
    /// cells (10 for 5, not the second level's own 7).
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_corner_from_the_first_level() {
        let g = super_grid(3, 4, 1, 8, &[&[]]);
        assert_eq!(g.super_place(2, (11, 3)), (11, 3));
        let g = super_grid(4, 5, 2, 7, &[&[]]);
        assert_eq!(g.super_place(1, (3, 13)), (2, 12));
    }

    /// 0x00A4A8F0-0x00A4A8F8 and the one store at 0x00A4A9E3: the moved place is the given entrance's alone; it is
    /// the same whatever the block's entrances are, and every super entrance keeps its own place.
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_moves_only_the_given_place() {
        let bare = super_grid(4, 4, 2, 8, &[&[], &[]]);
        let g = super_grid(4, 4, 2, 8, &[&[(3, 4)], &[(11, 2), (13, 5)]]);
        assert_eq!(g.super_place(1, (6, 9)), bare.super_place(1, (6, 9)));
        assert_eq!(g.super_place(1, (6, 9)), (6, 9));
        assert_eq!(g.super_entrance_cell(0, 0), (4, 3));
        assert_eq!(g.super_entrance_cell(1, 0), (2, 11));
        assert_eq!(g.super_entrance_cell(1, 1), (5, 13));
    }

    /// FindChildEntrance 0x00A4A080: the right two candidates are dropped when the first level's columns are odd and the
    /// GOAL's block is in the last column (0x00A4A0D6, 0x00A4A0E9), whichever column the super node is in.
    #[test]
    fn find_child_entrance_tests_the_goals_column_for_the_right_candidates() {
        let mut g = make(vec![0u8; 100], 10);
        let entrance = |parent: i32| Entrance {
            column: 5,
            row: 1,
            edges: Vec::new(),
            parent,
        };
        // Three columns by two rows of first-level blocks; only block 1, the top right child of super node 0, has an
        // entrance under it. Super columns: (3 + 1) / 2 = 2.
        let mut first: Vec<Vec<Entrance>> = vec![Vec::new(); 6];
        first[1] = vec![entrance(0)];
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells: 4,
                columns: 3,
                rows: 2,
                blocks: first,
            },
            GridLevel {
                block_cells: 8,
                columns: 2,
                rows: 1,
                blocks: vec![vec![entrance(-1)]; 2],
            },
        ]);
        // A goal block off the last column: all four are tried, block 1 is found.
        assert_eq!(g.find_child_entrance((0, 0), 0), Some((1, 0)));
        // A goal block in the last column (2 % 3 == 3 - 1): only the left two, which have none.
        assert_eq!(g.find_child_entrance((0, 0), 2), None);
        assert_eq!(g.find_child_entrance((0, 0), 5), None);
        // The super node in the last column (1): its children, base 2, are blocks 2, 5, then 3 and 6 (the raw index
        // wraps onto the next row, and block 6 is off the grid, with none).
        assert_eq!(g.find_child_entrance((1, 0), 0), None);
    }

    /// An open 8 by 8 grid, its first level 2 by 2 blocks of 4 cells, block 0's entrances at `entrances` ((row, column)
    /// and its edges each). Block 1's entrance 0 has two edges and block 2's one, so an edge to (1, 0) leads to an
    /// entrance of several and one to (2, 0) to an entrance of one. `walls` are cells of kind 9.
    fn flood_grid(entrances: &[((i32, i32), Vec<(u32, u8)>)], walls: &[(i32, i32)]) -> WalkGrid {
        let mut bytes = vec![0u8; 64];
        for &(r, c) in walls {
            bytes[(r * 8 + c) as usize] = 9;
        }
        let mut g = make(bytes, 8);
        let entrance = |(row, column): (i32, i32), edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
        };
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 4,
            columns: 2,
            rows: 2,
            blocks: vec![
                entrances
                    .iter()
                    .map(|(cell, edges)| entrance(*cell, edges.clone()))
                    .collect(),
                vec![entrance((1, 5), vec![(0, 0), (3, 0)])],
                vec![entrance((5, 1), vec![(0, 0)])],
                Vec::new(),
            ],
        }]);
        g
    }

    /// Two edges: an entrance that counts.
    fn many() -> Vec<(u32, u8)> {
        vec![(1, 0), (1, 0)]
    }

    /// `FloodFindRegion` (0x00A4B1D2-0x00A4B1D9, `IsWalkableCell` 0x00A49C50): a start cell of kind 9 or more, or off
    /// the grid (kind 9), has no region, even on a counted entrance's cell.
    #[test]
    fn flood_find_region_0x00a4b190_a_cell_of_kind_9_has_none() {
        let g = flood_grid(&[((1, 1), many()), ((1, 2), many())], &[(1, 1)]);
        assert_eq!(g.flood_find_region(1, 1, 0), None);
        assert_eq!(g.flood_find_region(-1, 1, 0), None);
        assert_eq!(g.flood_find_region(1, 2, 0), Some(1));
    }

    /// 0x00A4B247-0x00A4B26C: the start cell is queued first, so a counted entrance on it is the answer before any
    /// nearer-listed one beside it.
    #[test]
    fn flood_find_region_0x00a4b190_the_start_cell_is_tried_first() {
        let g = flood_grid(&[((1, 2), many()), ((1, 1), many())], &[]);
        assert_eq!(g.flood_find_region(1, 1, 0), Some(1));
    }

    /// 0x00A4B34D-0x00A4B352: an entrance of more than one edge counts; one passed over leaves the flood going.
    #[test]
    fn flood_find_region_0x00a4b190_two_edges_count() {
        let g = flood_grid(&[((0, 3), many())], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(0));
    }

    /// 0x00A4B358-0x00A4B41D: an entrance of one edge counts only where the entrance at its far end (`Neighbours`
    /// 0x00A4AB80) has more than one; one of no edges never does.
    #[test]
    fn flood_find_region_0x00a4b190_one_edge_counts_by_its_far_end() {
        let g = flood_grid(&[((0, 1), vec![(2, 0)]), ((0, 2), vec![(1, 0)])], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(1));
        let g = flood_grid(&[((0, 1), Vec::new()), ((0, 3), many())], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(1));
    }

    /// 0x00A4B2ED-0x00A4B45A: on one cell the entrances are tried in order and the first that counts answers; one there
    /// that does not count is passed over.
    #[test]
    fn flood_find_region_0x00a4b190_the_first_counted_entrance_on_a_cell() {
        let g = flood_grid(&[((2, 2), vec![(2, 0)]), ((2, 2), many()), ((2, 2), many())], &[]);
        assert_eq!(g.flood_find_region(2, 2, 0), Some(1));
    }

    /// 0x00A4B460, 0x00A4B5C2, 0x00A4B71A, 0x00A4B86B: breadth first, the neighbours below, above, left and right in that
    /// order: below before above, above before left, left before right, and one step before two.
    #[test]
    fn flood_find_region_0x00a4b190_below_above_left_right_breadth_first() {
        let from =
            |a: (i32, i32), b: (i32, i32)| flood_grid(&[(a, many()), (b, many())], &[]).flood_find_region(1, 1, 0);
        assert_eq!(from((0, 1), (2, 1)), Some(1));
        assert_eq!(from((1, 0), (0, 1)), Some(1));
        assert_eq!(from((1, 2), (1, 0)), Some(1));
        assert_eq!(from((1, 3), (1, 2)), Some(1));
    }

    /// 0x00A4B1FA-0x00A4B21B and the bounds at 0x00A4B46E, 0x00A4B5C6, 0x00A4B721, 0x00A4B877: the flood keeps to the
    /// square of the block's side the cell is in, its corner the cell's row and column rounded down to the side. An
    /// entrance walled off inside the square is not reached by the open way round past the square's bottom row, its
    /// right column, its top row or its left column (the last two from (5, 5), whose square starts at (4, 4)).
    #[test]
    fn flood_find_region_0x00a4b190_keeps_to_the_cells_square() {
        let g = flood_grid(&[((0, 3), many())], &[(0, 2), (1, 2), (2, 2)]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(0));
        let g = flood_grid(&[((0, 3), many())], &[(0, 2), (1, 2), (2, 2), (3, 2)]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        let g = flood_grid(&[((3, 0), many())], &[(2, 0), (2, 1), (2, 2), (2, 3)]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        let g = flood_grid(&[((0, 3), many())], &[(4, 6), (5, 6), (6, 6), (7, 6)]);
        assert_eq!(g.flood_find_region(5, 5, 0), None);
        let g = flood_grid(&[((3, 0), many())], &[(6, 4), (6, 5), (6, 6), (6, 7)]);
        assert_eq!(g.flood_find_region(5, 5, 0), None);
    }

    /// 0x00A4B216-0x00A4B219 and 0x00A4B329-0x00A4B331: a popped cell is matched to an entrance by place, its row in
    /// its square times the side plus its column there against the entrance's place in its block. So from (5, 5), in
    /// another block's square, block 0's entrance on (1, 2) is met on (5, 6) and one on (1, 1) on the start cell itself;
    /// with (5, 5) walled in, the entrance's own cell (1, 2) standing open is no way to it.
    #[test]
    fn flood_find_region_0x00a4b190_matches_an_entrance_by_its_place() {
        let g = flood_grid(&[((1, 2), many())], &[]);
        assert_eq!(g.flood_find_region(5, 5, 0), Some(0));
        assert_eq!(g.flood_find_region(1, 1, 0), Some(0));
        let g = flood_grid(&[((1, 2), many()), ((1, 1), many())], &[]);
        assert_eq!(g.flood_find_region(5, 5, 0), Some(1));
        let g = flood_grid(&[((1, 2), many())], &[(4, 5), (6, 5), (5, 4), (5, 6)]);
        assert_eq!(g.flood_find_region(5, 5, 0), None);
    }

    /// `CanStepCoarse` (0x00A49BF0): kind 9 bars a step and kind 8 does not (0x00A49C05, 0x00A49C1A); a height step of
    /// 0.5 m passes and more does not (0x00A49C2D-0x00A49C38); a grid without heights steps nowhere, its difference
    /// infinite (`CellHeightDifference` 0x00A49320).
    #[test]
    fn flood_find_region_0x00a4b190_steps_as_can_step_coarse() {
        let column = [(0, 1), (1, 1), (2, 1), (3, 1)];
        let g = flood_grid(&[((0, 2), many())], &column);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        let mut g = flood_grid(&[((0, 2), many())], &[]);
        let mut bytes = g.bytes.clone();
        for (r, c) in column {
            bytes[(r * 8 + c) as usize] = 8;
        }
        g.bytes = bytes;
        assert_eq!(g.flood_find_region(0, 0, 0), Some(0));
        let raised = |h: i16| {
            let mut g = flood_grid(&[((0, 2), many())], &[]);
            g.height_unit = 0.0625;
            g.heights = Arc::new((0..64).map(|i| if i % 8 >= 1 { h } else { 0 }).collect());
            g.flood_find_region(0, 0, 0)
        };
        assert_eq!(raised(8), Some(0));
        assert_eq!(raised(9), None);
        let mut g = flood_grid(&[((0, 1), many()), ((0, 0), Vec::new())], &[]);
        g.heights = Arc::new(Vec::new());
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        assert!(!g.can_step_coarse((0, 0), (0, 1)));
    }

    /// 0x00A4B5BA and the like: a cell is marked when queued and never queued again, so a flood over an open square
    /// with no counted entrance ends, with none.
    #[test]
    fn flood_find_region_0x00a4b190_queues_each_cell_once() {
        let g = flood_grid(&[((3, 3), Vec::new()), ((0, 3), vec![(2, 0)])], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
    }

    /// 0x00A4B9C0-0x00A4B9D4: the queue spent with no counted entrance reached is none (-1): the one counted entrance
    /// walled off by kind 9.
    #[test]
    fn flood_find_region_0x00a4b190_none_reached_is_none() {
        let g = flood_grid(&[((3, 3), many())], &[(2, 3), (3, 2)]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        assert_eq!(g.flood_find_region(3, 3, 0), Some(0));
    }

    /// `RegionOfCell` (0x00A4BA20): a cell off the grid is block -1 (`BlockOfCell` 0x00A49C70), whose count is -1
    /// (`EntranceCount` 0x00A49CC0), so it has no region (0x00A4BA44-0x00A4BA57).
    #[test]
    fn region_of_cell_0x00a4ba20_off_the_grid_has_none() {
        let g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[]);
        for (r, c) in [(-1, 0), (0, -1), (8, 0), (0, 8)] {
            assert_eq!(g.region_of(r, c), None, "{r}, {c}");
        }
        assert_eq!(g.region_of(0, 0), Some(0));
    }

    /// 0x00A49CD5: a block at or past the level's 2 x 2 is counted -1, so no region. On a grid 12 columns wide, cell
    /// (4, 9) is block 2 + 1 * 2 = 4, past the level; (0, 9) is block 2, a raw index wrapped onto the next row, of one
    /// entrance.
    #[test]
    fn region_of_cell_0x00a4ba20_a_block_past_the_level_has_none() {
        let mut g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[]);
        g.columns = 12;
        g.bytes = vec![0; 96];
        g.heights = Arc::new(vec![0; 96]);
        assert_eq!(g.region_of(4, 9), None);
        assert_eq!(g.region_of(0, 9), Some(0));
    }

    /// 0x00A4BA44: a block of no entrances (block 3 here) has no region.
    #[test]
    fn region_of_cell_0x00a4ba20_a_block_of_no_entrances_has_none() {
        let g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[]);
        assert_eq!(g.region_of(5, 5), None);
        assert_eq!(g.region_of(7, 7), None);
    }

    /// 0x00A4BA46-0x00A4BA4E: a block of exactly one entrance (block 1 here) is region 0 with no look at the cell, even
    /// a cell of kind 9 the flood would not start from.
    #[test]
    fn region_of_cell_0x00a4ba20_a_block_of_one_entrance_is_region_0() {
        let g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[(2, 6)]);
        assert_eq!(g.region_of(2, 6), Some(0));
        assert_eq!(g.region_of(0, 7), Some(0));
        assert_eq!(g.flood_find_region(2, 6, 1), None);
    }

    /// 0x00A4BA5E-0x00A4BA63: a block of several entrances answers `FloodFindRegion` (0x00A4B190) for the cell and its
    /// block: from (0, 0) past the uncounted entrance 0 to entrance 1; a cell of kind 9 there has none.
    #[test]
    fn region_of_cell_0x00a4ba20_several_entrances_flood() {
        let g = flood_grid(&[((0, 3), vec![(2, 0)]), ((3, 3), many())], &[(2, 2)]);
        assert_eq!(g.region_of(0, 0), Some(1));
        assert_eq!(g.region_of(0, 0), g.flood_find_region(0, 0, 0));
        assert_eq!(g.region_of(2, 2), None);
    }

    /// The block `BlockOfCell` (0x00A49C70) puts a cell in on an open grid of `rows` by `columns` whose first level has
    /// blocks of `block_cells` a side, `level_columns` by `level_rows` of them; none off the grid. Read through
    /// `RegionOfCell` (0x00A4BA20), which answers region 0 for any cell of a block of exactly one entrance: each block in
    /// turn is given the one entrance, the others none.
    fn cell_block(
        (rows, columns): (i32, i32),
        (block_cells, level_columns, level_rows): (i32, i32, i32),
        (row, column): (i32, i32),
    ) -> Option<u32> {
        let count = (level_columns * level_rows) as u32;
        let found: Vec<u32> = (0..count)
            .filter(|&marked| {
                let mut g = make(vec![0u8; (rows * columns) as usize], rows);
                (g.rows, g.columns) = (rows, columns);
                g.levels = Arc::new(vec![GridLevel {
                    block_cells,
                    columns: level_columns,
                    rows: level_rows,
                    blocks: (0..count)
                        .map(|b| {
                            if b == marked {
                                vec![Entrance {
                                    column: 0,
                                    row: 0,
                                    edges: Vec::new(),
                                    parent: -1,
                                }]
                            } else {
                                Vec::new()
                            }
                        })
                        .collect(),
                }]);
                g.region_of(row, column) == Some(0)
            })
            .collect();
        assert!(found.len() <= 1, "a cell is in one block at most: {found:?}");
        found.first().copied()
    }

    /// An 8-row by 12-column grid of 4-cell blocks, 3 by 2 of them.
    const BLOCK_GRID: (i32, i32) = (8, 12);
    const BLOCK_LEVEL: (i32, i32, i32) = (4, 3, 2);

    /// 0x00A49C75-0x00A49C77: a column below zero is no block.
    #[test]
    fn block_of_cell_0x00a49c70_negative_column_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (0, -1)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, -1)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, 0)), Some(3));
    }

    /// 0x00A49C7D-0x00A49C7F: a row below zero is no block.
    #[test]
    fn block_of_cell_0x00a49c70_negative_row_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (-1, 0)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (-1, 5)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (0, 5)), Some(1));
    }

    /// 0x00A49C84-0x00A49C87 (JGE against the grid's columns, +0x20): the last column has a block, the count has none.
    #[test]
    fn block_of_cell_0x00a49c70_column_at_the_count_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, 11)), Some(5));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, 12)), None);
    }

    /// 0x00A49C89-0x00A49C8C (JGE against the grid's rows, +0x24): the last row has a block, the count has none.
    #[test]
    fn block_of_cell_0x00a49c70_row_at_the_count_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (7, 5)), Some(4));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (8, 5)), None);
    }

    /// 0x00A49C8F-0x00A49CA1: column / block cells + (row / block cells) * the level's columns (this+4), each division
    /// truncated; the multiplier is the level's own count, whatever the grid's width.
    #[test]
    fn block_of_cell_0x00a49c70_is_column_over_side_plus_row_over_side_times_level_columns() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (0, 0)), Some(0));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (3, 3)), Some(0));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (3, 4)), Some(1));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (4, 3)), Some(3));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (6, 9)), Some(5));
        // A level of 7 columns over the same grid: row 5 is block row 1, so 1 * 7 + 1 / 4.
        assert_eq!(cell_block(BLOCK_GRID, (4, 7, 2), (5, 1)), Some(7));
        assert_eq!(cell_block(BLOCK_GRID, (4, 7, 2), (5, 9)), Some(9));
    }

    /// 0x00A49C84 / 0x00A49C89: the column is held to the columns and the row to the rows, on a grid that is not square.
    #[test]
    fn block_of_cell_0x00a49c70_row_and_column_each_meet_their_own_count() {
        // 8 rows by 12 columns: column 9 is past the rows but on the grid.
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (1, 9)), Some(2));
        // 12 rows by 8 columns: row 9 is past the columns but on the grid, column 8 is off it.
        assert_eq!(cell_block((12, 8), (4, 2, 3), (9, 1)), Some(4));
        assert_eq!(cell_block((12, 8), (4, 2, 3), (1, 8)), None);
    }

    /// Fixture: the first level's block side in cells for the super cost's tests.
    const SUPER_TEST_BLOCK_CELLS: i32 = 4;

    /// A 10 by 10 open grid with a first level of [`SUPER_TEST_BLOCK_CELLS`]-cell blocks (no entrances: the cost reads only
    /// the side and the cells).
    fn super_cost_grid() -> WalkGrid {
        let mut g = make(vec![0u8; 100], 10);
        g.levels = Arc::new(vec![GridLevel {
            block_cells: SUPER_TEST_BLOCK_CELLS,
            columns: 3,
            rows: 3,
            blocks: Vec::new(),
        }]);
        g
    }

    /// The penalty a charge adds in `MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670): twice `SuperBlockCells`
    /// (0x00A49CB0, itself twice the first level's block cells).
    fn super_side(g: &WalkGrid) -> f32 {
        (2 * g.super_block_cells()) as f32
    }

    /// Sets a cell's placeable counter (bits 4-5) to 1.
    fn set_placeable_counter(g: &mut WalkGrid, (r, c): (i32, i32)) {
        g.bytes[(r * g.columns + c) as usize] |= 1 << 4;
    }

    /// Sets a cell's crowd ring counter (bits 6-7) to 1.
    fn set_ring(g: &mut WalkGrid, (r, c): (i32, i32)) {
        g.bytes[(r * g.columns + c) as usize] |= 1 << 6;
    }

    /// `SuperBlockCells` (0x00A49CB0): twice the first level's block cells (`MOV EAX, [ECX]` / `ADD EAX, EAX`).
    #[test]
    fn super_block_cells_0x00a49cb0_is_twice_the_first_levels_block() {
        assert_eq!(super_cost_grid().super_block_cells(), 2 * SUPER_TEST_BLOCK_CELLS);
        // A second level of another side changes nothing: the answer is read from the first level's (this+0) alone.
        let mut g = super_cost_grid();
        let first = g.levels[0].clone();
        g.levels = Arc::new(vec![
            first,
            GridLevel {
                block_cells: 5,
                columns: 2,
                rows: 2,
                blocks: Vec::new(),
            },
        ]);
        assert_eq!(g.super_block_cells(), 2 * SUPER_TEST_BLOCK_CELLS);
    }

    /// 0x00A45670: the octile distance, the diagonal steps times the double sqrt(2) at 0x00B55040 plus the straight ones,
    /// rounded to a float once (0x00A4572B).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_is_the_octile_distance_rounded_once() {
        let g = super_cost_grid();
        // 3 diagonal steps and 2 straight: rows 1 to 4, columns 1 to 6; either way round.
        let expected = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        assert_eq!(g.map_super_abstraction_cost((1, 1), (4, 6), false), expected);
        assert_eq!(g.map_super_abstraction_cost((4, 6), (1, 1), false), expected);
        assert_eq!(g.map_super_abstraction_cost((1, 1), (1, 6), false), 5.0);
    }

    /// 0x00A45670: a step onto the goal (0x00A4571F) is the bare distance, whatever its cell holds.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_onto_the_goal_is_the_bare_distance() {
        let mut g = super_cost_grid();
        let to = (5, 5);
        g.set_kind(to.0, to.1, KIND_WALL);
        set_placeable_counter(&mut g, to);
        assert_eq!(g.map_super_abstraction_cost((5, 1), to, true), 4.0);
    }

    /// 0x00A45670: a step of no distance (0x00A45739-0x00A45742) costs 0, whatever its cell holds.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_no_distance_costs_nothing() {
        let mut g = super_cost_grid();
        let at = (5, 5);
        g.set_kind(at.0, at.1, KIND_WALL);
        set_placeable_counter(&mut g, at);
        assert_eq!(g.map_super_abstraction_cost(at, at, false), 0.0);
    }

    /// 0x00A45670: a placeable counter on the cell stepped onto adds twice `SuperBlockCells` (0x00A4574F, 0x00A4575B).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_a_placeable_counter_adds_twice_super_block_cells() {
        let mut g = super_cost_grid();
        let to = (5, 5);
        set_placeable_counter(&mut g, to);
        assert_eq!(g.map_super_abstraction_cost((5, 1), to, false), 4.0 + super_side(&g));
    }

    /// 0x00A45670: kind 8 and up, kind 6, or a crowd ring on the cell (0x00A45783-0x00A457B6) adds twice `SuperBlockCells`
    /// once, all three together included; kinds 5 and 7 and the rest add nothing.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_a_wall_a_stamp_or_a_ring_adds_once() {
        let from = (5, 1);
        let to = (5, 5);
        let side = super_side(&super_cost_grid());
        for kind in 0..16u8 {
            let mut g = super_cost_grid();
            g.set_kind(to.0, to.1, kind);
            let charged = kind >= KIND_WALL || kind == 6;
            let expected = if charged { 4.0 + side } else { 4.0 };
            assert_eq!(g.map_super_abstraction_cost(from, to, false), expected, "kind {kind}");
        }
        let mut g = super_cost_grid();
        set_ring(&mut g, to);
        assert_eq!(g.map_super_abstraction_cost(from, to, false), 4.0 + side, "a ring");
        g.set_kind(to.0, to.1, 6);
        assert_eq!(
            g.map_super_abstraction_cost(from, to, false),
            4.0 + side,
            "a ring on a stamp: once"
        );
        g.set_kind(to.0, to.1, KIND_WALL);
        assert_eq!(
            g.map_super_abstraction_cost(from, to, false),
            4.0 + side,
            "a ring on a wall: once"
        );
    }

    /// 0x00A45670: the placeable counter's charge and the cell's are both made, each added and rounded to a float in turn
    /// (0x00A4576E, 0x00A457CE).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_both_charges_add_in_turn() {
        let mut g = super_cost_grid();
        let (from, to) = ((1, 1), (4, 6));
        set_placeable_counter(&mut g, to);
        g.set_kind(to.0, to.1, KIND_WALL);
        let side = super_side(&g);
        let distance = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        let once = distance + side;
        assert_eq!(g.map_super_abstraction_cost(from, to, false), once + side);
    }

    /// 0x00A45670 has no neighbour scan (no `CanStepOnto` between 0x00A45670 and 0x00A457DD): a cell beside walls costs
    /// the bare distance.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_minds_no_neighbours() {
        let mut g = super_cost_grid();
        let to = (5, 5);
        for (dr, dc) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
            g.set_kind(to.0 + dr, to.1 + dc, KIND_WALL);
        }
        assert_eq!(g.map_super_abstraction_cost((5, 1), to, false), 4.0);
    }

    /// 0x00A45670 reads the cell of the node stepped onto (0x00A4574D, 0x00A45779), not the one stepped from; and as (row,
    /// column): a charge at (2, 7) adds nothing for a node at (7, 2).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_reads_the_to_cell_alone() {
        let mut g = super_cost_grid();
        let charged = (2, 7);
        g.set_kind(charged.0, charged.1, KIND_WALL);
        let side = super_side(&g);
        assert_eq!(g.map_super_abstraction_cost(charged, (2, 3), false), 4.0, "leaving it");
        assert_eq!(
            g.map_super_abstraction_cost((2, 3), charged, false),
            4.0 + side,
            "onto it"
        );
        assert_eq!(
            g.map_super_abstraction_cost((7, 6), (7, 2), false),
            4.0,
            "the transposed cell"
        );
    }

    /// The super route's A* (over 0x00A45670) weighs a charged node against a detour: a step onto a stamped cell costs more
    /// than a longer step onto open ground, as long as the detour is under twice `SuperBlockCells` longer.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_makes_a_short_detour_cheaper_than_a_charged_node() {
        let mut g = super_cost_grid();
        let from = (5, 1);
        let (stamped, open) = ((5, 4), (8, 4));
        g.set_kind(stamped.0, stamped.1, 6);
        let charged = g.map_super_abstraction_cost(from, stamped, false);
        let detour = g.map_super_abstraction_cost(from, open, false);
        assert!(
            detour > g.map_super_abstraction_cost(from, stamped, true),
            "the detour is longer"
        );
        assert!(detour < charged);
    }

    /// Fixture: the first level's block side in cells for the first-level cost's tests.
    const FIRST_TEST_BLOCK_CELLS: i32 = 5;
    /// Fixture: a block with one entrance.
    const ONE_ENTRANCE: u32 = 0;
    /// Fixture: a block with two entrances.
    const TWO_ENTRANCES: u32 = 1;
    /// Fixture: a block past the level's.
    const OFF_LEVEL: u32 = 99;

    /// A 10 by 10 open grid, its first level 2 by 2 blocks of [`FIRST_TEST_BLOCK_CELLS`]: [`ONE_ENTRANCE`] with one
    /// entrance, the others with two.
    fn first_cost_grid() -> WalkGrid {
        let mut g = make(vec![0u8; 100], 10);
        let entrance = Entrance {
            column: 0,
            row: 0,
            edges: Vec::new(),
            parent: -1,
        };
        let mut blocks = vec![vec![entrance.clone(); 2]; 4];
        blocks[ONE_ENTRANCE as usize] = vec![entrance];
        g.levels = Arc::new(vec![GridLevel {
            block_cells: FIRST_TEST_BLOCK_CELLS,
            columns: 2,
            rows: 2,
            blocks,
        }]);
        g
    }

    /// The charge 0x00A457E0 adds: twice the first level's block cells (0x00A458FE, 0x00A45A43).
    const FIRST_SIDE: f32 = (2 * FIRST_TEST_BLOCK_CELLS) as f32;

    /// A mover whose PersonalSpace is the cell's: its stamp radius (0.6 of it) is under the cell, not wide.
    fn narrow_mover(g: &WalkGrid) -> Mover {
        Mover {
            size: g.cell,
            class: 0,
            budget: None,
        }
    }

    /// A mover whose PersonalSpace is two cells: its stamp radius (0.6 of it) is over the cell, wide.
    fn wide_mover(g: &WalkGrid) -> Mover {
        Mover {
            size: 2.0 * g.cell,
            class: 0,
            budget: None,
        }
    }

    /// 0x00A457E0: the octile distance, the diagonals times the double sqrt(2) at 0x00B55040 plus the straight steps,
    /// rounded to a float once (0x00A4589C); either way round.
    #[test]
    fn map_abstraction_cost_0x00a457e0_is_the_octile_distance_rounded_once() {
        let g = first_cost_grid();
        let m = narrow_mover(&g);
        let expected = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        assert_eq!(g.map_abstraction_cost((1, 1), (4, 6), ONE_ENTRANCE, false, m), expected);
        assert_eq!(g.map_abstraction_cost((4, 6), (1, 1), ONE_ENTRANCE, false, m), expected);
        assert_eq!(g.map_abstraction_cost((2, 0), (2, 4), ONE_ENTRANCE, false, m), 4.0);
    }

    /// 0x00A457E0: a step onto the goal (0x00A45896) is the bare distance, whatever its cell and block hold.
    #[test]
    fn map_abstraction_cost_0x00a457e0_onto_the_goal_is_the_bare_distance() {
        let mut g = first_cost_grid();
        let to = (2, 4);
        g.set_kind(to.0, to.1, KIND_WALL);
        set_placeable_counter(&mut g, to);
        let m = wide_mover(&g);
        assert_eq!(g.map_abstraction_cost((2, 0), to, TWO_ENTRANCES, true, m), 4.0);
    }

    /// 0x00A457E0: a step of no distance (0x00A458AA-0x00A458B3) costs 0, whatever its cell and block hold.
    #[test]
    fn map_abstraction_cost_0x00a457e0_no_distance_costs_nothing() {
        let mut g = first_cost_grid();
        let at = (2, 4);
        g.set_kind(at.0, at.1, KIND_WALL);
        set_placeable_counter(&mut g, at);
        let m = wide_mover(&g);
        assert_eq!(g.map_abstraction_cost(at, at, TWO_ENTRANCES, false, m), 0.0);
    }

    /// 0x00A457E0: 1 more onto a block whose `EntranceCount` (0x00A49CC0) is other than 1 (0x00A458D0): two entrances, or a
    /// block off the level (-1); none for one entrance.
    #[test]
    fn map_abstraction_cost_0x00a457e0_adds_1_unless_the_block_has_one_entrance() {
        let g = first_cost_grid();
        let m = narrow_mover(&g);
        let (from, to) = ((2, 0), (2, 4));
        assert_eq!(g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m), 4.0);
        assert_eq!(g.map_abstraction_cost(from, to, TWO_ENTRANCES, false, m), 5.0);
        assert_eq!(g.map_abstraction_cost(from, to, OFF_LEVEL, false, m), 5.0);
    }

    /// [`first_cost_grid`]'s level (2 by 2 blocks) with every block's entrances taken away but `one`'s, which keeps one.
    fn one_entrance_in(one: u32) -> WalkGrid {
        let mut g = first_cost_grid();
        let mut level = g.levels[0].clone();
        for (b, entrances) in level.blocks.iter_mut().enumerate() {
            entrances.truncate(usize::from(b as u32 == one));
        }
        g.levels = Arc::new(vec![level]);
        g
    }

    /// The cost of a 4-cell straight step onto `block`: 4 where its `EntranceCount` (0x00A49CC0) is 1, 5 otherwise
    /// (`MapAbstractionSearchEnvironment::Cost` 0x00A457E0, the caller that reads it, at 0x00A458D0).
    fn cost_onto(g: &WalkGrid, block: u32) -> f32 {
        g.map_abstraction_cost((2, 0), (2, 4), block, false, narrow_mover(g))
    }

    /// 0x00A49CC6-0x00A49CCA: a negative block (the block word -1) is -1, no count, and costs the 1 more.
    #[test]
    fn entrance_count_0x00a49cc0_negative_block_has_none() {
        let g = one_entrance_in(0);
        assert_eq!(cost_onto(&g, 0), 4.0);
        assert_eq!(cost_onto(&g, -1i32 as u32), 5.0);
    }

    /// 0x00A49CCC-0x00A49CD5: the last block, columns * rows - 1, answers its count; columns * rows is off the level.
    #[test]
    fn entrance_count_0x00a49cc0_block_at_columns_times_rows_has_none() {
        let g = one_entrance_in(3);
        assert_eq!(cost_onto(&g, 3), 4.0);
        assert_eq!(cost_onto(&g, 4), 5.0);
    }

    /// 0x00A49CF2: a block on the level answers its own count, the blocks row by row; a count of none is other than 1.
    #[test]
    fn entrance_count_0x00a49cc0_answers_the_blocks_own_count() {
        // Block 2: the second row's first column of a level 2 blocks wide.
        let g = one_entrance_in(2);
        assert_eq!(cost_onto(&g, 2), 4.0);
        for empty in [0, 1, 3] {
            assert_eq!(cost_onto(&g, empty), 5.0, "block {empty} has no entrances");
        }
        // Two entrances are other than 1 as well.
        assert_eq!(cost_onto(&first_cost_grid(), TWO_ENTRANCES), 5.0);
    }

    /// 0x00A457E0: a placeable counter on the cell stepped onto adds twice the block cells (0x00A458F0-0x00A4590C).
    #[test]
    fn map_abstraction_cost_0x00a457e0_a_placeable_counter_adds_twice_the_block_cells() {
        let mut g = first_cost_grid();
        let to = (2, 4);
        set_placeable_counter(&mut g, to);
        let m = narrow_mover(&g);
        assert_eq!(
            g.map_abstraction_cost((2, 0), to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE
        );
    }

    /// 0x00A457E0: kind 8 and up, kind 6, or a crowd ring on the cell (0x00A4592A, 0x00A45932, 0x00A4594D) adds twice the
    /// block cells once, together too; kinds 5 and 7 and the rest nothing.
    #[test]
    fn map_abstraction_cost_0x00a457e0_a_wall_a_stamp_or_a_ring_adds_once() {
        let (from, to) = ((2, 0), (2, 4));
        for kind in 0..16u8 {
            let mut g = first_cost_grid();
            let m = narrow_mover(&g);
            g.set_kind(to.0, to.1, kind);
            let charged = kind >= KIND_WALL || kind == 6;
            let expected = if charged { 4.0 + FIRST_SIDE } else { 4.0 };
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
                expected,
                "kind {kind}"
            );
        }
        let mut g = first_cost_grid();
        let m = narrow_mover(&g);
        set_ring(&mut g, to);
        assert_eq!(
            g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "a ring"
        );
        g.set_kind(to.0, to.1, 6);
        assert_eq!(
            g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "a ring on a stamp"
        );
        g.set_kind(to.0, to.1, KIND_WALL);
        assert_eq!(
            g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "a ring on a wall"
        );
    }

    /// 0x00A457E0: for a wide mover (the environment's byte +4, 0x00A45955) any of the eight neighbours that `CanStepOnto`
    /// (0x00A455A0) refuses, kind 8 and up or off the grid, adds the charge; for a narrow mover 0x00A45958 jumps past the eight calls, and a
    /// neighbour of kind 7 or under is no charge.
    #[test]
    fn map_abstraction_cost_0x00a457e0_a_wide_mover_minds_each_blocked_neighbour() {
        let (from, to) = ((5, 1), (5, 5));
        for (dr, dc) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
            let mut g = first_cost_grid();
            let (wide, narrow) = (wide_mover(&g), narrow_mover(&g));
            g.set_kind(to.0 + dr, to.1 + dc, KIND_DOOR);
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, wide),
                4.0,
                "({dr}, {dc}) a door"
            );
            g.set_kind(to.0 + dr, to.1 + dc, KIND_WALL);
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, wide),
                4.0 + FIRST_SIDE,
                "({dr}, {dc})"
            );
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, narrow),
                4.0,
                "({dr}, {dc}) narrow"
            );
        }
        // A cell on the grid's edge: its neighbours off the grid are kind 9.
        let g = first_cost_grid();
        let edge = (0, 5);
        assert_eq!(
            g.map_abstraction_cost((0, 1), edge, ONE_ENTRANCE, false, wide_mover(&g)),
            4.0 + FIRST_SIDE
        );
        assert_eq!(
            g.map_abstraction_cost((0, 1), edge, ONE_ENTRANCE, false, narrow_mover(&g)),
            4.0
        );
    }

    /// 0x00A457E0: a wide mover's blocked neighbour and the cell's own wall are one charge (both to 0x00A45A3E).
    #[test]
    fn map_abstraction_cost_0x00a457e0_the_neighbour_and_the_cell_are_one_charge() {
        let mut g = first_cost_grid();
        let to = (5, 5);
        g.set_kind(to.0, to.1, KIND_WALL);
        g.set_kind(to.0, to.1 + 1, KIND_WALL);
        set_ring(&mut g, to);
        let m = wide_mover(&g);
        assert_eq!(
            g.map_abstraction_cost((5, 1), to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE
        );
    }

    /// 0x00A457E0 adds and rounds to a float in turn: the entrance's 1 (0x00A458DF), the counter's side (0x00A4590C), the
    /// cell's (0x00A45A51).
    #[test]
    fn map_abstraction_cost_0x00a457e0_adds_its_charges_in_turn() {
        let mut g = first_cost_grid();
        let (from, to) = ((1, 1), (4, 6));
        set_placeable_counter(&mut g, to);
        g.set_kind(to.0, to.1, KIND_WALL);
        let m = narrow_mover(&g);
        let distance = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        let entrance = distance + 1.0;
        let counter = entrance + FIRST_SIDE;
        assert_eq!(
            g.map_abstraction_cost(from, to, TWO_ENTRANCES, false, m),
            counter + FIRST_SIDE
        );
    }

    /// 0x00A457E0 reads the cell stepped onto (0x00A458BE pushes its column then its row), not the one stepped from, and
    /// as (row, column): a wall at (2, 7) adds nothing for a node at (7, 2).
    #[test]
    fn map_abstraction_cost_0x00a457e0_reads_the_to_cell_alone() {
        let mut g = first_cost_grid();
        let charged = (2, 7);
        g.set_kind(charged.0, charged.1, KIND_WALL);
        let m = narrow_mover(&g);
        assert_eq!(
            g.map_abstraction_cost(charged, (2, 3), ONE_ENTRANCE, false, m),
            4.0,
            "leaving it"
        );
        assert_eq!(
            g.map_abstraction_cost((2, 3), charged, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "onto it"
        );
        assert_eq!(
            g.map_abstraction_cost((7, 6), (7, 2), ONE_ENTRANCE, false, m),
            4.0,
            "the transposed cell"
        );
    }

    fn block_at(g: &WalkGrid, column: i32, row: i32) -> u32 {
        (column + g.levels[0].columns * row) as u32
    }

    #[test]
    fn the_second_level_is_searched_first_and_a_long_route_confines_the_first_to_its_corridor() {
        let (start, goal) = ((1, 1), (1, 8 * 8 - 3));
        let g = strip(8);
        // The super route: one node a second-level block, the upper entrances (the lower has no way across).
        let (a, b) = (
            g.super_node((0, 0)).unwrap(),
            g.super_node((block_at(&g, 15, 0), 0)).unwrap(),
        );
        let route = g
            .super_route(a, b, start, goal, Mover::default())
            .expect("a super route");
        assert_eq!(route.len(), 8);
        assert!(route.iter().all(|&(_, e)| e == 0));
        // Eight nodes are over five: the first level keeps to the upper chain though the lower costs it less.
        let Coarse::Route(cells) = g.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert_eq!(cells.len(), 16);
        assert!(cells.iter().all(|c| c.0 < 4), "{cells:?}");
        let mut one = g.clone();
        Arc::make_mut(&mut one.levels).truncate(1);
        let Coarse::Route(free) = one.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert!(free.iter().any(|c| c.0 >= 4), "{free:?}");
    }

    /// A long walk is answered in pieces: RequestPath answers 3 with the path object as each call left it (the move update
    /// walks it, 0x007A935F), so the walker has the first leg's committed cells alone on the first leg's call, and the
    /// later legs (0x00A4D1F0, one a call, 0x00A4E1B0) lengthen it until it reaches the goal (the vanilla wolf's 6-point,
    /// 8.3 m path that grew to 18 points over half a second, #429). `points_at` is the path a walker has after n calls.
    /// The traced vanilla walk of #429 (a brought wolf standing while its request answers 4 for several updates): a search
    /// that needs several RequestPath calls (0x0073EA80, one an update) answers 4 on each of its setup's calls (the second
    /// level's A*, then the first level's, 0x00A4D8E0) and gives the walker nothing to walk until its first leg's stretch,
    /// a part of the way only, which the later calls lengthen.
    #[test]
    fn a_search_that_needs_several_calls_answers_4_on_each_until_its_first_stretch() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut call = || {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| false,
                None,
                None,
                &mut Randoms::default(),
            )
            .answer
        };
        let (first, second, third) = (call(), call(), call());
        assert_eq!(
            (first, second),
            (Answer::Searching, Answer::Searching),
            "the setup's two calls"
        );
        let Answer::Path { points, done: false } = third else {
            panic!("the first leg's stretch: {third:?}");
        };
        assert!(
            points.len() >= 2 && points.last().unwrap().xy().distance(b) > 4.0,
            "{points:?}"
        );
        assert!(
            matches!(call(), Answer::Path { done: false, .. }),
            "the later calls go on with it"
        );
    }

    /// `IsSmoothingDone` (0x00A4C4A0) answers false for a path not yet done (the search's byte +1 clear, 0x00A4C4A6 JZ
    /// 0x00A4C50A) before it reads the far-goal byte: a long walk with the byte set every call still answers its first
    /// stretches as not done.
    #[test]
    fn a_path_not_yet_done_is_not_settled_by_the_far_goal_byte() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut call = || {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| true,
                None,
                None,
                &mut Randoms::default(),
            )
            .answer
        };
        let (first, second, third) = (call(), call(), call());
        assert_eq!((first, second), (Answer::Searching, Answer::Searching));
        assert!(
            matches!(third, Answer::Path { done: false, .. }),
            "the first leg's stretch is not done: {third:?}"
        );
        let fourth = call();
        assert!(
            matches!(fourth, Answer::Path { done: false, .. }),
            "nor the next: {fourth:?}"
        );
    }

    /// `MovementPath::Step` (0x00A62640) stores the far-goal byte afresh before each driver call (0x00A6265D-0x00A62666):
    /// a done path its walker has not walked is not settled while the byte is clear, and the first call that finds it set
    /// answers the path done.
    #[test]
    fn movement_path_step_takes_the_far_goal_byte_afresh_on_each_call() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let far = std::cell::Cell::new(false);
        let mut search = None;
        let mut rng = Randoms::default();
        let mut call = || {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| far.get(),
                None,
                None,
                &mut rng,
            )
            .answer
        };
        // The walker stays at its start: with the byte clear the path is never settled, however long the search runs.
        for n in 0..300 {
            let answer = call();
            assert!(
                matches!(answer, Answer::Searching | Answer::Path { done: false, .. }),
                "call {n} with the byte clear: {answer:?}"
            );
        }
        far.set(true);
        let answer = call();
        assert!(
            matches!(answer, Answer::Path { done: true, .. }),
            "the byte set on this call settles it: {answer:?}"
        );
    }

    /// `MovementPath::Step` (0x00A62640) answers World::Step's answer as it is (0x00A626D7 to RET): the setup's 4s are
    /// RequestPath's 4s, and a slice's path is the search's points as the slice left them.
    #[test]
    fn movement_path_step_answers_the_drivers_slice_unchanged() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut rng = Randoms::default();
        let mut answers = Vec::new();
        for _ in 0..3 {
            let answer = g
                .request(
                    &mut search,
                    a,
                    b,
                    Mover::default(),
                    Some(0),
                    &|_| false,
                    None,
                    None,
                    &mut rng,
                )
                .answer;
            answers.push(answer);
        }
        assert_eq!((&answers[0], &answers[1]), (&Answer::Searching, &Answer::Searching));
        let Answer::Path { points, done: false } = &answers[2] else {
            panic!("the first leg's slice: {:?}", answers[2]);
        };
        let kept = &search.as_ref().expect("the search").driver.smoother.points;
        assert_eq!(points, kept, "the slice's points, as the search keeps them");
    }

    /// Fixture: the strip's long walk (start (1, 1), goal (1, 61)), a search after `calls` RequestPath calls, and the
    /// strip with its goal cell blocked, where a call that finds no search under way would repair the goal.
    fn strip_search(calls: usize) -> (WalkGrid, Vec2, Vec2, Option<PathSearch>) {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut rng = Randoms::default();
        for _ in 0..calls {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| false,
                None,
                None,
                &mut rng,
            );
        }
        let mut blocked = g.clone();
        blocked.set_kind(1, 8 * 8 - 3, BLOCKED_KIND);
        (blocked, a, b, search)
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): with no path record (+0x14 null, 0x0073D6E6) no search is under way,
    /// so RequestPath settles the ends afresh: a blocked goal is repaired.
    #[test]
    fn has_path_search_0x0073d6e0_no_record_is_no_search_under_way() {
        let (blocked, a, b, search) = strip_search(0);
        assert!(search.is_none());
        assert!(blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the setup's active byte set (0x0073D6EB) is a search under way whatever
    /// the super route holds: the ends are kept, a blocked goal not repaired.
    #[test]
    fn has_path_search_0x0073d6e0_the_active_byte_alone_is_a_search_under_way() {
        let (blocked, a, b, mut search) = strip_search(2);
        let s = search.as_mut().expect("the search");
        assert!(
            s.driver.active && !s.found(),
            "the first level's plan sets the active byte"
        );
        s.driver.supers.clear();
        assert!(!blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the active byte clear, a super route of any item (0x0073D6FC) is a
    /// search under way: after the second level's A* alone, the ends are kept.
    #[test]
    fn has_path_search_0x0073d6e0_a_super_route_alone_is_a_search_under_way() {
        let (blocked, a, b, search) = strip_search(1);
        let s = search.as_ref().expect("the search");
        assert!(
            !s.driver.active && !s.driver.supers.is_empty(),
            "the second level's route alone"
        );
        assert!(!blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the active byte clear and the super route empty (0x0073D6F2,
    /// 0x0073D6FC) is no search under way, a record or not: the ends are settled afresh.
    #[test]
    fn has_path_search_0x0073d6e0_no_active_byte_and_no_super_route_is_no_search_under_way() {
        let (blocked, a, b, mut search) = strip_search(1);
        let s = search.as_mut().expect("the search");
        assert!(!s.driver.active);
        s.driver.supers.clear();
        assert!(blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// RequestPath (0x0073EA80) keeps the ends of a search under way (0x0073D6E0 answering 1 skips the settling at
    /// 0x0073EB91): a later call from elsewhere, toward elsewhere, walks the first call's ends.
    #[test]
    fn request_path_0x0073ea80_keeps_the_ends_of_a_search_under_way() {
        let (_, _, _, mut search) = strip_search(1);
        let first = search.as_ref().map(|s| (s.start, s.goal)).expect("the search");
        let g = strip(8);
        let (c, d) = (g.centre(2, 3).xy(), g.centre(2, 8 * 8 - 5).xy());
        g.request(
            &mut search,
            c,
            d,
            Mover::default(),
            Some(0),
            &|_| false,
            None,
            None,
            &mut Randoms::default(),
        );
        let s = search.as_ref().expect("the search");
        assert_ne!(first, (c, d));
        assert_eq!((s.start, s.goal), first);
    }

    /// One RequestPath call of a walk no creature makes, the far-goal byte clear.
    fn request_once(
        g: &WalkGrid,
        search: &mut Option<PathSearch>,
        from: Vec2,
        to: Vec2,
        scene: Option<&dyn Scene>,
    ) -> Request {
        g.request(
            search,
            from,
            to,
            Mover::default(),
            Some(0),
            &|_| false,
            scene,
            None,
            &mut Randoms::default(),
        )
    }

    /// RequestPath (0x0073EA80): a path whose found byte is set (+0x9D, 0x0073EAFD) answers 1 at once, whatever ends the
    /// call gives: nothing settled, the search's ends as they were, no creature moved.
    #[test]
    fn request_path_0x0073ea80_answers_1_at_once_once_found() {
        let g = make(vec![0u8; 400], 20);
        let (a, b) = (g.centre(10, 2).xy(), g.centre(10, 17).xy());
        let mut search = None;
        let first = request_once(&g, &mut search, a, b, None);
        assert!(
            matches!(first.answer, Answer::Path { done: true, .. }),
            "{:?}",
            first.answer
        );
        assert!(search.as_ref().is_some_and(PathSearch::found));
        let again = request_once(&g, &mut search, g.centre(3, 3).xy(), g.centre(15, 15).xy(), None);
        assert_eq!(again.answer, Answer::Found);
        assert_eq!(again.moved_start, None);
        let s = search.as_ref().expect("the search");
        assert_eq!((s.start, s.goal), (a, b));
    }

    /// RequestPath (0x0073EA80) with no search under way takes a free start and a free goal as given (both IsFree passing,
    /// 0x0073EC5D and 0x0073ECD9): they are the path's start and goal (SetStart 0x0073ED4A, SetGoal 0x0073ED5C), no
    /// creature moved.
    #[test]
    fn request_path_0x0073ea80_takes_free_ends_as_given() {
        let mut g = make(vec![0u8; 400], 20);
        // A wall across the way, so the search is under way after the call rather than found.
        for r in 0..19 {
            g.set_kind(r, 10, BLOCKED_KIND);
        }
        let (a, b) = (g.centre(10, 2).xy(), g.centre(10, 17).xy());
        let mut search = None;
        let request = request_once(&g, &mut search, a, b, None);
        assert_eq!(request.moved_start, None);
        let s = search.as_ref().expect("the search");
        assert_eq!((s.start, s.goal), (a, b));
    }

    /// RequestPath (0x0073EA80): a start that is not free, which FanSearch cannot place within 5 m (0x0073ECF5 failing), is
    /// placed by NearestFree within the same reach (0x0073ED20), whose rows reach sideways a metre a point; the creature is
    /// put there (SetPosition 0x0073ED32) and the path starts there.
    #[test]
    fn request_path_0x0073ea80_moves_the_creature_to_nearest_frees_start() {
        let mut g = make(vec![9u8; 6400], 80);
        let start = g.centre(40, 20).xy();
        let goal = g.centre(40, 40).xy();
        // The one free patch near the start: 1.5 m along the way and 6 m across it, beyond the fan's 5 m.
        let pocket = start + Vec2::new(1.5, 6.0);
        assert!(pocket.distance(start) > START_REACH);
        for centre in [g.cell_of(pocket), g.cell_of(goal)] {
            for r in centre.0 - 1..=centre.0 + 1 {
                for c in centre.1 - 1..=centre.1 + 1 {
                    g.set_kind(r, c, 0);
                }
            }
        }
        let mut search = None;
        let request = request_once(&g, &mut search, start, goal, None);
        let moved = request.moved_start.expect("the creature is moved");
        assert_eq!(g.cell_of(moved), g.cell_of(pocket));
        assert_eq!(
            search.as_ref().map(|s| s.start),
            Some(moved),
            "the path starts where the creature is put"
        );
    }

    /// RequestPath (0x0073EA80): a straight walk of the ends that passes (Direct 0x00A626F0, 0x0073ED99) clears the path and
    /// makes it the two points start and goal (0x0073ED9B-0x0073EDDB), the answer 1.
    #[test]
    fn request_path_0x0073ea80_a_straight_walk_is_the_two_ends() {
        let g = make(vec![0u8; 400], 20);
        let (a, b) = (g.centre(10, 2).xy(), g.centre(4, 17).xy());
        let mut search = None;
        let Answer::Path { points, done: true } = request_once(&g, &mut search, a, b, None).answer else {
            panic!("the answer 1");
        };
        assert_eq!(points.iter().map(|p| p.xy()).collect::<Vec<_>>(), [a, b]);
    }

    /// RequestPath (0x0073EA80) sets the found byte only on the answer 1 (SetFound 0x0073EFA7): the setup's 4s and a
    /// slice's partial path leave it clear, and the next call searches on.
    #[test]
    fn request_path_0x0073ea80_only_the_answer_1_marks_the_search_found() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        assert_eq!(request_once(&g, &mut search, a, b, None).answer, Answer::Searching);
        assert!(!search.as_ref().is_some_and(PathSearch::found));
        assert_eq!(request_once(&g, &mut search, a, b, None).answer, Answer::Searching);
        let partial = request_once(&g, &mut search, a, b, None).answer;
        assert!(matches!(partial, Answer::Path { done: false, .. }), "{partial:?}");
        assert!(!search.as_ref().is_some_and(PathSearch::found));
        assert_ne!(request_once(&g, &mut search, a, b, None).answer, Answer::Found);
    }

    /// A level whose physics walk line is clear or not, counting its casts; heights are the points' own.
    struct Lines {
        clear: bool,
        cast: std::cell::Cell<usize>,
    }

    impl Scene for Lines {
        fn ground_height(&self, at: Vec3) -> f32 {
            at.z
        }
        fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32) -> bool {
            self.cast.set(self.cast.get() + 1);
            self.clear
        }
        fn location_ray_clear(&self, _: &crate::world::placement::SafeProbe, _: Vec3) -> bool {
            true
        }
    }

    /// A call whose search answers 5 (its start far off the grid, which is free but has no cell: 0x00A4E1B0's setup), the
    /// goal on a grid all of `height` tenths of a metre and the start's ground at 0: the answer and the casts of the line.
    fn fallback(height: i16, clear: bool) -> (Answer, usize, Vec2, Vec2) {
        let mut g = make(vec![0u8; 100], 10);
        g.heights = Arc::new(vec![height; 100]);
        g.height_unit = 0.1;
        let (start, goal) = (Vec2::new(1000.0, 1000.0), g.centre(5, 5).xy());
        let scene = Lines {
            clear,
            cast: std::cell::Cell::new(0),
        };
        let answer = request_once(&g, &mut None, start, goal, Some(&scene)).answer;
        (answer, scene.cast.get(), start, goal)
    }

    /// RequestPath (0x0073EA80): a 5 or 8 with the ends' heights within 0.5 m, at most (0x0073EEA2, `TEST AH,0x41; JP`),
    /// casts the physics line (0x00685920): clear, the path is the two ends and the answer 1 (0x0073EF0E-0x0073EF57);
    /// blocked, 5.
    #[test]
    fn request_path_0x0073ea80_a_5_within_half_a_metre_of_height_takes_the_physics_line() {
        let (answer, cast, start, goal) = fallback(5, true);
        assert_eq!(cast, 1);
        let Answer::Path { points, done: true } = answer else {
            panic!("the answer 1: {answer:?}");
        };
        assert_eq!(points.iter().map(|p| p.xy()).collect::<Vec<_>>(), [start, goal]);
        let (answer, cast, ..) = fallback(5, false);
        assert_eq!((answer, cast), (Answer::NoPath, 1));
    }

    /// RequestPath (0x0073EA80): a 5 or 8 with the ends' heights more than 0.5 m apart is the answer as it is, no physics
    /// line cast (0x0073EEAD jumps to the stamps' putting back).
    #[test]
    fn request_path_0x0073ea80_a_5_with_the_ends_over_half_a_metre_apart_casts_no_line() {
        let (answer, cast, ..) = fallback(6, true);
        assert_eq!((answer, cast), (Answer::NoPath, 0));
    }

    /// A level whose physics walk line is clear, keeping the clearance each cast is given.
    struct Climbs(std::cell::RefCell<Vec<f32>>);

    impl Scene for Climbs {
        fn ground_height(&self, at: Vec3) -> f32 {
            at.z
        }
        fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn walk_line(&self, _: Vec3, _: Vec3, _: f32, clearance: f32) -> bool {
            self.0.borrow_mut().push(clearance);
            true
        }
        fn location_ray_clear(&self, _: &crate::world::placement::SafeProbe, _: Vec3) -> bool {
            true
        }
    }

    /// `CCArea::GetGridClearance` (0x0067C950): WalkSegment's climb cap is the area's own grid clearance, whatever ends
    /// the line has: the point passed in is overwritten with the area's id (0x0067C959) before
    /// `Pathfinding::Grid::GetClearance` (0x00A46830) reads the grid's +0x34. Each physics line RequestPath's last fallback
    /// casts is given the grid's clearance as written, 0 and above 1 included.
    #[test]
    fn get_grid_clearance_0x0067c950_the_walk_line_climbs_the_grid_clearance_whatever_its_ends() {
        for clearance in [2.5, 0.0, 0.75] {
            let mut g = make(vec![0u8; 100], 10);
            g.clearance = clearance;
            let scene = Climbs(Default::default());
            for (start, goal) in [
                (Vec2::new(1000.0, 1000.0), g.centre(5, 5).xy()),
                (Vec2::new(-500.0, 2000.0), g.centre(2, 7).xy()),
            ] {
                let answer = request_once(&g, &mut None, start, goal, Some(&scene)).answer;
                assert!(matches!(answer, Answer::Path { done: true, .. }), "{answer:?}");
            }
            assert_eq!(*scene.0.borrow(), [clearance, clearance]);
        }
    }

    #[test]
    fn a_long_route_answers_with_a_partial_path_first_and_the_later_calls_lengthen_it_to_the_goal() {
        let (start, goal) = ((1, 1), (1, 8 * 8 - 3));
        let g = strip(8);
        let (a, b) = (g.centre(start.0, start.1).xy(), g.centre(goal.0, goal.1).xy());
        let route = g.find_route(a, b, Mover::default()).expect("a route");
        assert!(
            route.trace.len() > 1,
            "{:?}",
            route.trace.iter().map(|t| t.0).collect::<Vec<_>>()
        );
        // The first answer, on the first leg's call, is a stretch of the way only.
        let first = route.points_at(route.call);
        assert!(first.len() >= 2 && first.len() < route.points.len());
        assert!(first.last().unwrap().xy().distance(b) > 4.0, "{first:?}");
        // Before that call there is no path made yet; at the search's end the path is the whole.
        assert!(route.trace[0].0 == route.call);
        let last_call = route.trace.last().unwrap().0;
        assert_eq!(route.points_at(last_call), &route.points[..]);
        assert!(route.points.last().unwrap().xy().distance(b) < 0.6);
        // It only lengthens toward the goal: each later path ends no farther from the goal than the first did.
        let from_goal = |p: &[Vec3]| p.last().unwrap().xy().distance(b);
        let mut ends: Vec<f32> = route.trace.iter().map(|(_, p)| from_goal(p)).collect();
        ends.dedup();
        assert!(ends.first() > ends.last());
    }

    #[test]
    fn a_super_route_of_five_nodes_or_fewer_confines_nothing() {
        let (start, goal) = ((1, 1), (1, 4 * 8 - 3));
        let g = strip(4);
        let Coarse::Route(cells) = g.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert!(cells.iter().any(|c| c.0 >= 4), "{cells:?}");
    }

    #[test]
    fn a_super_route_of_26_nodes_or_more_is_planned_to_its_middle_and_asked_again_there() {
        let n = 30;
        let (start, goal) = ((1, 1), (1, 8 * n - 3));
        let g = strip(n);
        // The engine's route is goal-first, so its index 15 of 30 is the 15th from the goal: second-level block 14, whose
        // first-level entrance is the top left child's (block 28 of the upper row).
        let Coarse::Midway(cells) = g.coarse_route(start, goal) else {
            panic!("a plan to the middle");
        };
        assert_eq!(cells.last(), Some(&(1, 4 * 28 + 2)));
        assert_eq!(g.find_child_entrance((14, 0), 0), Some((block_at(&g, 28, 0), 0)));
        assert_eq!(g.find_child_entrance((14, 1), 0), Some((block_at(&g, 28, 1), 0)));
        // The search asks again from there and gets to the goal.
        let found = g.search_route(start, goal, Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none());
        assert_eq!(found.cells.last(), Some(&goal));
        assert!(found.cells.contains(&(1, 4 * 28 + 2)));
        // 25 nodes are planned whole.
        let g = strip(25);
        assert!(matches!(g.coarse_route((1, 1), (1, 8 * 25 - 3)), Coarse::Route(_)));
    }

    /// Setup (0x00A4D8E0, 0x00A4D9DB to 0x00A4D9ED) answers 8 when an end's cell has no region: here the goal is in block
    /// 8, which has no entrances. Nothing is planned and there is no route.
    #[test]
    fn setup_0x00a4d8e0_an_end_with_no_region_is_no_route() {
        let g = three_blocks(&[(3, 6)], 0);
        assert!(g.region_of(12, 12).is_none());
        assert!(matches!(g.coarse_route((2, 1), (12, 12)), Coarse::Nowhere));
        assert!(g.search_route((2, 1), (12, 12), Mover::default()).is_none());
        assert!(g.search_route((12, 12), (2, 1), Mover::default()).is_none());
    }

    /// Setup (0x00A4DA43 to 0x00A4DA94) answers 7 when both ends are in one block and region. The route is empty and
    /// the fine search runs from the start in the same driver call, so the first leg is on call 1 with no 4 before it.
    #[test]
    fn setup_0x00a4d8e0_both_ends_in_one_region_run_the_fine_search_in_the_same_call() {
        let g = three_blocks(&[(3, 6)], 0);
        assert!(matches!(g.coarse_route((1, 1), (3, 3)), Coarse::Same));
        let found = g.search_route((1, 1), (3, 3), Mover::default()).expect("a search");
        assert!(found.complete);
        assert_eq!(found.first_leg, 1);
        assert_eq!(found.cells.last(), Some(&(3, 3)));
    }

    /// Setup goes straight to the first level (0x00A4DAB1 to 0x00A4DB02) on a grid of one level, or when both ends
    /// share a parent node. That is one 4 before the first leg, on call 2. Ends whose parents differ on two levels
    /// get the second level's search first: two 4s, the first leg on call 3.
    #[test]
    fn setup_0x00a4d8e0_one_level_or_one_parent_plans_the_first_level_in_one_call() {
        let g = strip(8);
        let far = (1, 8 * 8 - 3);
        let two = g.search_route((1, 1), far, Mover::default()).expect("a search");
        assert_eq!(two.first_leg, 3);
        // Blocks 0 and 1 are both under super block 0, entrance 0: the same parent node.
        let near = g.search_route((1, 1), (1, 6), Mover::default()).expect("a search");
        assert_eq!(near.first_leg, 2);
        let mut one = g.clone();
        Arc::make_mut(&mut one.levels).truncate(1);
        let flat = one.search_route((1, 1), far, Mover::default()).expect("a search");
        assert_eq!(flat.first_leg, 2);
        assert!(flat.complete);
    }

    /// No first-level route between the ends' nodes clears the active byte and answers 5 (0x00A4DD1A): with block 0's
    /// entrance cut from every other, there is no route and no path.
    #[test]
    fn setup_0x00a4d8e0_no_first_level_route_is_no_path() {
        let mut g = three_blocks(&[(3, 6)], 0);
        Arc::make_mut(&mut g.levels)[0].blocks[0][0].edges.clear();
        assert!(matches!(g.coarse_route((2, 1), (2, 13)), Coarse::Nowhere));
        assert!(g.search_route((2, 1), (2, 13), Mover::default()).is_none());
    }

    /// Setup's 4 sets the route index to 0 (0x00A4DD28), so the first leg after it starts from the walk's start and
    /// runs to the route's first node. After a door's 6 on the first leg, the super route stays (a search under way,
    /// 0x0073D6E0), so the next call re-runs the first level's setup (a 4). With the door opened meanwhile, the call
    /// after that is the first leg again: from the exact start to block 1's entrance (1, 6), not on to a later node.
    #[test]
    fn setup_0x00a4d8e0_a_re_setup_after_a_door_starts_the_legs_over_from_the_start() {
        let mut shut = strip(8);
        for r in 0..8 {
            shut.set_kind(r, 4, KIND_WALL);
        }
        shut.set_kind(1, 4, KIND_DOOR);
        let mut open = shut.clone();
        open.set_kind(1, 4, 0);
        let (a, b) = (shut.centre(1, 1).xy(), shut.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut rng = Randoms::default();
        let mut ask = |g: &WalkGrid, search: &mut Option<PathSearch>| {
            g.request(
                search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| false,
                None,
                None,
                &mut rng,
            )
            .answer
        };
        assert_eq!(ask(&shut, &mut search), Answer::Searching, "the second level's search");
        assert_eq!(ask(&shut, &mut search), Answer::Searching, "the first level's");
        assert!(
            matches!(ask(&shut, &mut search), Answer::Barred(_)),
            "the first leg's door"
        );
        assert_eq!(
            ask(&open, &mut search),
            Answer::Searching,
            "the first level's setup again"
        );
        let Answer::Path { points, done: false } = ask(&open, &mut search) else {
            panic!("the first leg again");
        };
        assert_eq!(points.first().map(|p| p.xy()), Some(a));
        let last = open.cell_of(points.last().expect("points").xy());
        assert!(last.1 < 6, "the leg to (1, 6): {points:?}");
    }

    /// A second-level search that finds no route answers 5 (0x00A4DB95 to 0x00A4DBA9) and the first level is not tried:
    /// with the second level's edges cut there is no path, though the first level alone has one.
    #[test]
    fn setup_0x00a4d8e0_no_second_level_route_is_no_path_with_no_fallback() {
        let mut g = strip(8);
        let far = (1, 8 * 8 - 3);
        for block in &mut Arc::make_mut(&mut g.levels)[1].blocks {
            for entrance in block {
                entrance.edges.clear();
            }
        }
        assert!(matches!(g.coarse_route((1, 1), far), Coarse::Nowhere));
        assert!(g.search_route((1, 1), far, Mover::default()).is_none());
        let mut one = g.clone();
        Arc::make_mut(&mut one.levels).truncate(1);
        assert!(matches!(one.coarse_route((1, 1), far), Coarse::Route(_)));
    }

    /// The route mask is set for a super route of more than [`SUPER_MASK_OVER`] nodes (the unsigned compare with 5 at
    /// 0x00A4DBBB): a strip of exactly that many second-level blocks leaves the first level free to take the cheaper
    /// lower chain, and one block more keeps it to the upper, under the super route's nodes.
    #[test]
    fn setup_0x00a4d8e0_the_route_mask_is_set_over_five_super_nodes() {
        let cells = |n: i32| match strip(n).coarse_route((1, 1), (1, 8 * n - 3)) {
            Coarse::Route(cells) => cells,
            _ => panic!("a route"),
        };
        let at = SUPER_MASK_OVER as i32;
        let free = cells(at);
        assert!(free.iter().any(|c| c.0 >= 4), "{free:?}");
        let masked = cells(at + 1);
        assert!(masked.iter().all(|c| c.0 < 4), "{masked:?}");
    }

    /// A super route of more than [`SUPER_MIDPOINT_OVER`] nodes whose middle node has no child entrance answers 5
    /// (0x00A4DC27 to 0x00A4DC35): the middle node is second-level block 14's entrance 0, and with the upper children
    /// of that block given the parent 1 none of its four children has an entrance under it.
    #[test]
    fn setup_0x00a4d8e0_a_long_route_with_no_child_entrance_at_its_middle_is_no_path() {
        let n = 30;
        let (start, goal) = ((1, 1), (1, 8 * n - 3));
        let mut g = strip(n);
        assert!(matches!(g.coarse_route(start, goal), Coarse::Midway(_)));
        for block in [28, 29] {
            Arc::make_mut(&mut g.levels)[0].blocks[block][0].parent = 1;
        }
        assert_eq!(g.find_child_entrance((14, 0), 0), None);
        assert!(matches!(g.coarse_route(start, goal), Coarse::Nowhere));
        assert!(g.search_route(start, goal, Mover::default()).is_none());
    }

    /// Step (0x00A4E2A3 to 0x00A4E2D3): with a super route of more than [`SUPER_MIDPOINT_OVER`] nodes, the driver's
    /// [`REPLAN_CALL`]th call is ReplanLongRoute's, and RequestPath answers its 4 in the middle of the slices that make
    /// the path. On a route of exactly [`SUPER_MIDPOINT_OVER`] super nodes that call is a slice like the others.
    #[test]
    fn step_0x00a4e1b0_the_tenth_call_of_a_long_route_is_the_replans_4() {
        let answers = |n: i32| {
            let g = strip(n);
            let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * n - 3).xy());
            let mut search = None;
            let mut rng = Randoms::default();
            (0..REPLAN_CALL)
                .map(|_| {
                    g.request(
                        &mut search,
                        a,
                        b,
                        Mover::default(),
                        Some(0),
                        &|_| false,
                        None,
                        None,
                        &mut rng,
                    )
                    .answer
                })
                .collect::<Vec<_>>()
        };
        let long = answers(30);
        assert_eq!(
            (&long[0], &long[1]),
            (&Answer::Searching, &Answer::Searching),
            "the setup's calls"
        );
        for (k, answer) in long.iter().enumerate().take(REPLAN_CALL - 1).skip(2) {
            assert!(
                matches!(answer, Answer::Path { done: false, .. }),
                "call {}: {answer:?}",
                k + 1
            );
        }
        assert_eq!(long[REPLAN_CALL - 1], Answer::Searching, "the replan");
        let whole = answers(SUPER_MIDPOINT_OVER as i32);
        assert!(
            matches!(whole[REPLAN_CALL - 1], Answer::Path { done: false, .. }),
            "{:?}",
            whole[REPLAN_CALL - 1]
        );
    }

    /// Step (0x00A4E287) zeroes W.44 on each call that runs Setup, after the head has taken the follower's waypoint
    /// into it (0x00A4E1E6): a follower index given on the setup's calls is forgotten, and the calls after them answer
    /// as those of a search whose follower was at 0 all along.
    #[test]
    fn step_0x00a4e1b0_a_follower_taken_on_the_setups_calls_is_forgotten() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let answers = |during_setup: usize| {
            let mut search = None;
            let mut rng = Randoms::default();
            (0..8)
                .map(|call| {
                    let follower = if call < 2 { during_setup } else { 0 };
                    g.request(
                        &mut search,
                        a,
                        b,
                        Mover::default(),
                        Some(follower),
                        &|_| false,
                        None,
                        None,
                        &mut rng,
                    )
                    .answer
                })
                .collect::<Vec<_>>()
        };
        let plain = answers(0);
        assert_eq!(
            (&plain[0], &plain[1]),
            (&Answer::Searching, &Answer::Searching),
            "the setup's calls"
        );
        assert!(matches!(plain[2], Answer::Path { done: false, .. }), "{:?}", plain[2]);
        assert_eq!(answers(9), plain);
    }

    /// The strip's upper first-level blocks `from..=to` (block c of the upper row is block c), each at entrance 0.
    fn upper(range: std::ops::RangeInclusive<u32>) -> Vec<(u32, u8)> {
        range.map(|b| (b, 0)).collect()
    }

    /// ReplanLongRoute answers 8 when the goal's cell has no region (0x00A4DE37 to 0x00A4DE4E), before it drops
    /// anything: the route is as it was. A cell off the grid has no block either, and the region test comes first, so the
    /// 5 for no block (0x00A4DF4C) is never reached from here.
    #[test]
    fn replan_long_route_0x00a4dda0_a_goal_with_no_region_is_8_and_drops_nothing() {
        let g = strip(4);
        let supers: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
        let mut nodes = upper(0..=3);
        assert!(!g.replan(&mut nodes, &supers, (1, 40), Mover::default()));
        assert_eq!(nodes, upper(0..=3));
        assert!(!g.replan(&mut nodes, &supers, (-1, 2), Mover::default()));
        assert_eq!(nodes, upper(0..=3));
    }

    /// ReplanLongRoute drops the route's last two nodes (0x00A4DE5F, 0x00A4DE66) and searches from the new last node to
    /// the goal cell's block and region. It appends what it finds start-first, without repeating the node that joins
    /// (0x00A4E041). Here the two dropped nodes are lower blocks 9 and 10, off the way, and the rest runs along the upper
    /// chain to block 7.
    #[test]
    fn replan_long_route_0x00a4dda0_drops_two_nodes_and_appends_the_rest_from_the_new_tail() {
        let g = strip(4);
        let supers: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
        let mut nodes = vec![(0, 0), (1, 0), (9, 0), (10, 0)];
        assert!(g.replan(&mut nodes, &supers, (1, 30), Mover::default()));
        assert_eq!(nodes, upper(0..=7));
    }

    /// The search is confined to the super route from its goal end up to and including the new tail's parent node
    /// (0x00A4DEC1 to 0x00A4DF40). With the tail in super block 1, super block 0 is outside the corridor: a goal there has
    /// no route, nothing is appended, and the answer is 4 all the same (0x00A4DFBA). With the tail in super block 0 the
    /// corridor is the whole route, and the goal's node is appended.
    #[test]
    fn replan_long_route_0x00a4dda0_keeps_to_the_super_route_from_the_tails_parent_to_the_goal() {
        let g = strip(4);
        let supers: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
        let mut nodes = upper(0..=5);
        assert!(
            g.replan(&mut nodes, &supers, (1, 1), Mover::default()),
            "4 with nothing found"
        );
        assert_eq!(nodes, upper(0..=3));
        let mut nodes = upper(0..=3);
        assert!(g.replan(&mut nodes, &supers, (1, 1), Mover::default()));
        assert_eq!(nodes, vec![(0, 0), (1, 0), (0, 0)]);
    }

    /// When the tail's parent node is not on the super route, the loop runs to its end and the whole super route is the
    /// corridor (0x00A4DEC3 to 0x00A4DF37).
    #[test]
    fn replan_long_route_0x00a4dda0_a_tail_parent_off_the_super_route_takes_the_whole_route() {
        let g = strip(4);
        // Super block 0 is missing: the tail, block 1, has parent (0, 0).
        let supers: Vec<(u32, u8)> = (1..4).map(|k| (k, 0)).collect();
        let mut nodes = vec![(0, 0), (1, 0), (9, 0), (10, 0)];
        assert!(g.replan(&mut nodes, &supers, (1, 30), Mover::default()));
        assert_eq!(nodes, upper(0..=7));
    }

    /// The replan's first-level environment keeps its wide byte as its constructor set it, clear (0x00A45E40, 0x00A45E65).
    /// Only Setup copies in the path's wide flag (0x00A4D950). On a strip whose lower entrances each have a wall below and
    /// whose upper entrances cost nothing extra, a wide mover's neighbour scan would turn Setup's search to the upper chain.
    /// The replan's search is the narrow mover's either way: the lower chain.
    #[test]
    fn replan_long_route_0x00a4dda0_plans_as_a_narrow_mover_whatever_the_movers_width() {
        let mut g = strip(4);
        for c in 1..7 {
            g.set_kind(1, 4 * c + 2, 0);
        }
        for c in 2..7 {
            g.set_kind(6, 4 * c + 2, KIND_WALL);
        }
        let (wide, narrow) = (wide_mover(&g), narrow_mover(&g));
        assert!(wide.is_wide(g.cell) && !narrow.is_wide(g.cell));
        // The tail, lower block 9, has parent (0, 1), first on this route, so the corridor is all of it: both chains.
        let supers: Vec<(u32, u8)> = (0..4).flat_map(|k| [(k, 1), (k, 0)]).collect();
        let lower: Vec<(u32, u8)> = (8..=15).map(|b| (b, 0)).collect();
        let goal = (5, 30);
        for m in [narrow, wide] {
            let mut nodes = vec![(8, 0), (9, 0), (2, 0), (3, 0)];
            assert!(g.replan(&mut nodes, &supers, goal, m));
            assert_eq!(nodes, lower, "{m:?}");
        }
        // With the byte set, as Setup's search has it, the wide mover takes the upper chain.
        let mask = WalkGrid::set_route_mask(&supers);
        let to_cell = g.override_entrance_place(15, goal).expect("a place");
        let from_cell = g.node_cell((9, 0));
        let setup = g
            .first_level_route((9, 0), (15, 0), from_cell, to_cell, Some(&mask), wide, true)
            .expect("a route");
        assert!(setup.contains(&(0, 0)), "{setup:?}");
        let narrowed = g
            .first_level_route((9, 0), (15, 0), from_cell, to_cell, Some(&mask), wide, false)
            .expect("a route");
        assert_eq!(narrowed, (9..=15).map(|b| (b, 0)).collect::<Vec<_>>());
    }

    /// For its search ReplanLongRoute puts the goal's node at the goal's own cell (OverrideEntrancePlace at 0x00A4DF7A,
    /// put back at 0x00A4DFB5), so the step onto the goal is measured to that cell and not to the entrance's. Three
    /// blocks of 8 cells in a row: the tail in block 0, block 1's two entrances at the top and the bottom, each with an
    /// edge on to block 2's one entrance at the top. A goal at the top of block 2 is reached by the top entrance, one at
    /// the bottom by the bottom entrance, which from the goal's entrance's own place would be the longer way.
    #[test]
    fn replan_long_route_0x00a4dda0_measures_the_step_onto_the_goal_to_the_goals_cell() {
        let mut g = make(vec![0u8; 24 * 8], 24);
        g.rows = 8;
        g.heights = Arc::new(vec![0; 24 * 8]);
        let entrance = |row: i32, column: i32, edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
        };
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 8,
            columns: 3,
            rows: 1,
            blocks: vec![
                vec![entrance(4, 4, vec![(1, 0), (1, 1)])],
                vec![entrance(0, 12, vec![(2, 0)]), entrance(7, 12, vec![(2, 0)])],
                vec![entrance(0, 20, Vec::new())],
            ],
        }]);
        let rest = |goal: (i32, i32)| {
            let mut nodes = vec![(0, 0), (1, 0), (1, 1)];
            assert!(g.replan(&mut nodes, &[], goal, Mover::default()));
            nodes
        };
        assert_eq!(rest((0, 20)), vec![(0, 0), (1, 0), (2, 0)]);
        assert_eq!(rest((7, 20)), vec![(0, 0), (1, 1), (2, 0)]);
    }

    /// The direction code of a step as the engine stores it (0x00A552E0), and the cells of a path where it changes.
    fn turns(path: &[(i32, i32)]) -> usize {
        let steps: Vec<(i32, i32)> = path.windows(2).map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1)).collect();
        steps.windows(2).filter(|w| w[0] != w[1]).count()
    }

    #[test]
    fn a_wide_mover_pays_the_coarse_penalty_for_a_blocked_neighbour_of_an_entrance_a_narrow_one_does_not() {
        // A door leaf's cell (kind 8) beside the entrance cell (12, 12), as on Ishal's first floor.
        let mut g = make(vec![0u8; 625], 25);
        g.set_kind(12, 13, 8);
        let (narrow, wide) = (
            // A stamp radius of 0.6 x PersonalSpace at the cell's size: PersonalSpace 0.5 / 0.6.
            Mover {
                size: g.cell / 0.6,
                class: 0,
                budget: None,
            },
            Mover {
                size: g.cell / 0.6 + 0.1,
                class: 0,
                budget: None,
            },
        );
        // Wide is 0.6 x PersonalSpace over the cell (MovementController::Step 0x00A62640): the cell's own size is not.
        assert!(!narrow.is_wide(g.cell) && wide.is_wide(g.cell));
        /// Fixture: the penalty's side.
        const SIDE: f32 = 20.0;
        /// Fixture: no penalty.
        const NONE: f32 = 0.0;
        /// Fixture: the entrance cell.
        const ENTRANCE: (i32, i32) = (12, 12);
        /// Fixture: a cell beside the entrance.
        const NEXT_TO: (i32, i32) = (12, 13);
        /// Fixture: a cell far from any blocked one.
        const FAR: (i32, i32) = (5, 5);

        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, narrow, true), NONE);
        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, wide, true), SIDE);
        // The entrance cell itself kind 8 costs both; a cell with no blocked neighbour costs neither.
        assert_eq!(g.coarse_penalty(NONE, NEXT_TO, SIDE, narrow, true), SIDE);
        assert_eq!(g.coarse_penalty(NONE, FAR, SIDE, wide, true), NONE);
        // The neighbour term and the cell's own are one charge, not two.
        g.set_kind(12, 12, 8);
        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, wide, true), SIDE);
        // The second level's cost (0x00A45670) has no neighbour scan: a wide mover beside a kind 8 cell pays nothing for it.
        g.set_kind(12, 12, 0);
        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, wide, false), NONE);
    }

    #[test]
    fn a_change_of_direction_costs_a_step_so_the_fine_path_runs_straight_then_diagonal() {
        // Open ground: from (0, 0) to (6, 12) every mix of six diagonal steps and six straight ones costs the same
        // 15; with a charge of 1.0 for each turn (0x00A5534D) the cheapest has one turn, as a zigzag has eleven.
        let g = make(vec![0u8; 20 * 20], 20);
        let path = g.search((0, 0), (6, 12), Mover::default()).expect("a path");
        assert_eq!(path.len(), 13);
        assert_eq!(turns(&path), 1, "{path:?}");
        // Without the charge a cell's step cost is the step alone: the retry after a failed leg (penalties off).
        let mut stamped = make(vec![0u8; 100], 10);
        stamped.set_kind(5, 4, 6);
        assert!(stamped.step_cost((5, 4), false, Mover::default(), true, (0, 0)) > 1.0);
        assert_eq!(stamped.step_cost((5, 4), false, Mover::default(), false, (0, 0)), 1.0);
        assert_eq!(stamped.step_cost((5, 4), true, Mover::default(), false, (0, 0)), 1.5);
    }

    #[test]
    fn a_sharp_turn_at_a_legs_end_commits_half_the_run_in_the_end_block_and_an_obtuse_one_a_quarter() {
        let g = row_of_blocks();
        // A leg along row 2 from column 0 to the entrance (2, 7), the first cells of block 1 (columns 5 to 9) at its end.
        let path: Vec<(i32, i32)> = (0..=7).map(|c| (2, c)).collect();
        // Straight on: the rays out of the end are opposite (squared difference 4, not under 1.0), so IsGentleTurn is 0 and
        // the corner is cut, but the angle there is obtuse and the halved run is halved again to 0.
        assert!(corner_is_sharp((2, 0), (2, 7), (2, 12)));
        assert!(corner_is_obtuse((2, 0), (2, 7), (2, 12)));
        assert_eq!(g.corner_cut(&path, (2, 12)), 0);
        // Back on itself (rays 0 degrees apart, a hairpin): gentle, nothing cut (0x00A4C140 returns 1).
        assert!(!corner_is_sharp((2, 0), (2, 7), (2, 3)));
        assert_eq!(g.corner_cut(&path, (2, 3)), 0);
        // Rays 59 degrees apart are gentle, 61 are not: the squared difference 2 - 2 cos(a) crosses 1.0 at 60.
        assert!(!corner_is_sharp((0, -1000), (0, 0), (857, -515)));
        assert!(corner_is_sharp((0, -1000), (0, 0), (875, -485)));
        // A zero ray is (1, 0), the x axis (Vector3::Normalized's floor): with `p1 == p2` and `p3` along +x the rays are
        // equal, gentle; with `p3` along -x they are opposite, sharp.
        assert!(!corner_is_sharp((5, 5), (5, 5), (5, 9)));
        assert!(corner_is_sharp((5, 5), (5, 5), (5, 1)));
        // Down at the entrance: sharp, the run of block 1's cells before the end is 2 (columns 6 and 5), half of it 1.
        assert!(corner_is_sharp((2, 0), (2, 7), (12, 7)));
        assert!(!corner_is_obtuse((2, 0), (2, 7), (12, 7)));
        assert_eq!(g.corner_cut(&path, (12, 7)), 1);
        // Down and on to the right: the angle at the entrance is obtuse as well, the half is halved: 0 of 1.
        assert!(corner_is_sharp((2, 0), (2, 7), (12, 9)));
        assert!(corner_is_obtuse((2, 0), (2, 7), (12, 9)));
        assert_eq!(g.corner_cut(&path, (12, 9)), 0);
        // A longer run: from column 0 to 9 along row 2 into block 1, 4 cells at the end before the end cell: half is 2.
        let long: Vec<(i32, i32)> = (0..=9).map(|c| (2, c)).collect();
        assert_eq!(g.corner_cut(&long, (12, 9)), 2);
        // The same run of 4 turning down and on to (12, 12): sharp and obtuse (81 + 109 under 244), so 4 >> 1 >> 1 = 1.
        assert!(corner_is_sharp((2, 0), (2, 9), (12, 12)));
        assert!(corner_is_obtuse((2, 0), (2, 9), (12, 12)));
        assert_eq!(g.corner_cut(&long, (12, 12)), 1);
    }

    /// `IsGentleTurn` (0x00A4C140, 0x00A4C27B-0x00A4C288) answers 1 where the unit rays out of `p2` differ by a squared
    /// length under 1.0: a hairpin (the same ray, 0) and rays 45 degrees apart (2 - sqrt 2) are gentle, not sharp.
    #[test]
    fn is_gentle_turn_0x00a4c140_rays_under_60_degrees_apart_are_gentle() {
        assert!(!corner_is_sharp((0, -5), (0, 0), (0, -9)));
        assert!(!corner_is_sharp((0, -4), (0, 0), (3, -3)));
        assert!(
            !corner_is_sharp((4, 4), (1, 1), (1, 6)),
            "45 degrees away from the origin too"
        );
    }

    /// `IsGentleTurn` (0x00A4C286, 0x00A4C293) answers 0 for a squared difference of 1.0 or more: straight on (opposite
    /// rays, 4) and a right angle (2) are sharp.
    #[test]
    fn is_gentle_turn_0x00a4c140_straight_on_and_right_angles_are_sharp() {
        assert!(corner_is_sharp((0, -4), (0, 0), (0, 6)));
        assert!(corner_is_sharp((0, -4), (0, 0), (5, 0)));
        assert!(corner_is_sharp((-3, 2), (0, 2), (0, 9)));
    }

    /// `IsGentleTurn`'s compare is strict (`TEST AH, 0x5` / `JP` at 0x00A4C286): 60 degrees (a squared difference of 1.0)
    /// is not gentle. No two cells make 60 degrees exactly, so the edge is pinned from both sides a tenth of a degree off:
    /// 59.9 gentle, 60.1 sharp.
    #[test]
    fn is_gentle_turn_0x00a4c140_sixty_degrees_is_the_strict_edge() {
        assert!(!corner_is_sharp((0, -10000), (0, 0), (8652, -5015)));
        assert!(corner_is_sharp((0, -10000), (0, 0), (8669, -4985)));
    }

    /// `IsGentleTurn` (0x00A4C1B9, 0x00A4C20D): a ray of no length is `Vector3::Normalized`'s (1, 0, 0), +x: with `p1` on
    /// `p2` the turn is gentle toward +x, sharp toward -x and sharp at right angles; with both on `p2` the rays are equal.
    #[test]
    fn is_gentle_turn_0x00a4c140_a_ray_of_no_length_is_plus_x() {
        assert!(!corner_is_sharp((3, 3), (3, 3), (3, 8)));
        assert!(corner_is_sharp((3, 3), (3, 3), (3, 0)));
        assert!(corner_is_sharp((3, 3), (3, 3), (8, 3)));
        assert!(!corner_is_sharp((3, 8), (3, 3), (3, 3)), "p3 on p2 the same");
        assert!(!corner_is_sharp((3, 3), (3, 3), (3, 3)));
    }

    /// `IsGentleTurn` normalises both rays (0x00451A30): only their directions count, so points scaled out along the same
    /// rays answer the same.
    #[test]
    fn is_gentle_turn_0x00a4c140_reads_the_rays_directions_not_their_lengths() {
        let cases = [
            ((0, -4), (3, -3)),
            ((0, -4), (0, 6)),
            ((0, -4), (5, 0)),
            ((2, -1), (1, -3)),
        ];
        for (a, c) in cases {
            let want = corner_is_sharp(a, (0, 0), c);
            for k in [2, 3, 17] {
                assert_eq!(
                    corner_is_sharp((a.0 * k, a.1 * k), (0, 0), c),
                    want,
                    "{a:?} x{k}, {c:?}"
                );
                assert_eq!(
                    corner_is_sharp(a, (0, 0), (c.0 * k, c.1 * k)),
                    want,
                    "{a:?}, {c:?} x{k}"
                );
            }
        }
    }

    /// `IsGentleTurn` is symmetric in `p1` and `p3`: |u1 - u2| squared is |u2 - u1| squared.
    #[test]
    fn is_gentle_turn_0x00a4c140_is_symmetric_in_its_outer_points() {
        let cases = [
            ((0, -4), (0, 0), (3, -3)),
            ((0, -4), (0, 0), (5, 0)),
            ((0, -10000), (0, 0), (8652, -5015)),
            ((0, -10000), (0, 0), (8669, -4985)),
            ((3, 3), (3, 3), (3, 0)),
        ];
        for (a, b, c) in cases {
            assert_eq!(corner_is_sharp(a, b, c), corner_is_sharp(c, b, a), "{a:?} {b:?} {c:?}");
        }
    }

    /// Each point's first argument to `IsGentleTurn` is its x, the column (the row its y): a point on `p2` is +x, so a ray
    /// along the columns is gentle against it and one along the rows is a right angle. RunLeg (0x00A4D57D) cuts the
    /// corner only on 0, so a gentle turn cuts nothing ([`WalkGrid::corner_cut`]).
    #[test]
    fn is_gentle_turn_0x00a4c140_takes_the_column_for_x() {
        assert!(!corner_is_sharp((5, 5), (5, 5), (5, 9)), "along the columns");
        assert!(corner_is_sharp((5, 5), (5, 5), (9, 5)), "along the rows");
        let g = row_of_blocks();
        let path: Vec<(i32, i32)> = (0..=7).map(|c| (2, c)).collect();
        assert!(!corner_is_sharp((2, 0), (2, 7), (2, 3)));
        assert_eq!(g.corner_cut(&path, (2, 3)), 0);
    }

    #[test]
    fn the_coarse_search_weighs_its_estimate_and_so_can_miss_the_cheapest_route() {
        // S to G through A costs 11, through B 11.5. Unweighted A goes first (f 11 against 11.5) and the route is through
        // it; at 1.2 B does (12.5 against 13), and G, found through B at 11.5, comes out before A.
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![a, b],
                _ => vec![g],
            },
            |x, y| match (x, y) {
                (x, y) if x == s && y == a => 1.0,
                (x, y) if x == s && y == b => 6.5,
                (x, _) if x == a => 10.0,
                _ => 5.0,
            },
            |n| match n {
                n if n == a => 10.0,
                n if n == b => 5.0,
                _ => 0.0,
            },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// PushOpenNode (0x00A53340): a node's g is its parent's g plus the step (0x00A53372), so a route's cost adds up over
    /// its steps. S to G direct costs 2.5; S, A, B, G costs 1 a step, 3 in all, so G, pushed at 2.5, is not relaxed.
    #[test]
    fn push_open_node_adds_the_step_to_the_parents_g() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![a, g],
                n if n == a => vec![b],
                _ => vec![g],
            },
            |x, y| if x == s && y == g { 2.5 } else { 1.0 },
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, g]));
    }

    /// PushOpenNode notes the node it was pushed from as the parent (0x00A533A4), and a lower g found later replaces it:
    /// G, pushed from S at 5, is reached through A at 2, and the route runs through A.
    #[test]
    fn push_open_node_notes_the_current_node_as_parent() {
        let (s, a, g) = ((0, 0), (1, 0), (2, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![g, a] } else { vec![g] },
            |x, y| if x == s && y == g { 5.0 } else { 1.0 },
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, a, g]));
    }

    /// The weight is the double at 0xAFEBC0, the float 1.2 widened (0x00A53394), and f is rounded to a float once
    /// (0x00A5339F). A at g 0, estimate 50000: f is 60000.0023841858 wide, 60000.00390625 as a float (with the double
    /// nearest 1.2 it would be 60000). B at g 60000.00390625, estimate 0, has that f too: a tie, and the larger g, B's,
    /// goes first; its step to G costs 0, so G ties A again with the larger g and the route runs through B. With 1.2
    /// itself A would be under B by more than the heap's tolerance and the route would run through A.
    #[test]
    fn push_open_node_weighs_the_estimate_by_the_float_1_2_widened() {
        assert_eq!(ESTIMATE_WEIGHT, f64::from(1.2f32));
        assert_ne!(ESTIMATE_WEIGHT, 1.2);
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a, b] } else { vec![g] },
            |x, y| match (x, y) {
                // 60000.00390625: 60000 and one float step (1/256 at this size).
                (x, y) if x == s && y == b => 60000.0 + 1.0 / 256.0,
                (x, _) if x == a => 1.0,
                _ => 0.0,
            },
            |n| if n == a { 50000.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// The pushed node goes on the engine's open list (`AStarSearch::HeapPush` 0x00A53200): among f's within the
    /// tolerance the larger g comes first. A at g 0, estimate 10, and B at g 12, estimate 0, tie at 12; B goes first and
    /// its G, at g 12, beats A again, so the route runs through B though A's step to G is as cheap.
    #[test]
    fn push_open_node_puts_the_larger_g_first_among_equal_f() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a, b] } else { vec![g] },
            |x, y| if x == s && y == b { 12.0 } else { 0.0 },
            |n| if n == a { 10.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// Fixture: the cell the step-cost tests price, in the middle of a 10 by 10 grid.
    const COST_CELL: (i32, i32) = (5, 5);
    /// Fixture: a goal away from [`COST_CELL`] and its neighbours.
    const COST_GOAL: (i32, i32) = (0, 9);

    /// A 10 by 10 grid of kind 0 with the given cells' whole bytes: the kind in bits 0-3, the placeable counter in 4-5,
    /// the crowding ring in 6-7.
    fn cost_grid(cells: &[((i32, i32), u8)]) -> WalkGrid {
        let mut bytes = vec![0u8; 100];
        for &((r, c), b) in cells {
            bytes[(r * 10 + c) as usize] = b;
        }
        make(bytes, 10)
    }

    fn class(class: u8) -> Mover {
        Mover {
            class,
            ..Mover::default()
        }
    }

    /// `MapSearchEnvironment::Cost` (0x00A45AA0): the octile distance, 1 an orthogonal step, 1.5 a diagonal (the 1.5 at
    /// 0x00B03BE8), on a cell with nothing to charge.
    #[test]
    fn cost_0x00a45aa0_is_one_orthogonal_and_one_and_a_half_diagonal() {
        let g = cost_grid(&[]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, true, COST_GOAL), 1.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, true, COST_GOAL), 1.5);
        }
    }

    /// 0x00A45B28: the penalties-off byte (+8) returns the bare distance, whatever the cell holds.
    #[test]
    fn cost_0x00a45aa0_with_penalties_off_is_the_bare_distance() {
        let g = cost_grid(&[(COST_CELL, 7 | 0x10 | 0x40), ((4, 4), 8), ((6, 6), 7)]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, false, COST_GOAL), 1.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, false, COST_GOAL), 1.5);
        }
        let stamp = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(stamp.step_cost(COST_CELL, false, class(0), false, COST_GOAL), 1.0);
    }

    /// 0x00A45B32: a step onto the goal is the bare distance, charges and all left off.
    #[test]
    fn cost_0x00a45aa0_onto_the_goal_is_the_bare_distance() {
        let g = cost_grid(&[(COST_CELL, 7 | 0x10 | 0x40), ((4, 4), 8), ((6, 6), 7)]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, true, COST_CELL), 1.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, true, COST_CELL), 1.5);
        }
        let stamp = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(stamp.step_cost(COST_CELL, false, class(0), true, COST_CELL), 1.0);
    }

    /// 0x00A45B76-0x00A45B85: a mover without the +0xC0 byte (class 0) pays 7 (0x00B21118) on kind 6, nothing on kind 5.
    #[test]
    fn cost_0x00a45aa0_class_zero_pays_seven_on_kind_six_only() {
        let six = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(six.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 8.0);
        assert_eq!(six.step_cost(COST_CELL, true, class(0), true, COST_GOAL), 8.5);
        let five = cost_grid(&[(COST_CELL, 5)]);
        assert_eq!(five.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0);
    }

    /// 0x00A45B5C-0x00A45B6E: a mover with the +0xC0 byte (class != 0) pays 7 on kind 5, nothing on kind 6.
    #[test]
    fn cost_0x00a45aa0_other_class_pays_seven_on_kind_five_only() {
        let five = cost_grid(&[(COST_CELL, 5)]);
        assert_eq!(five.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 8.0);
        assert_eq!(five.step_cost(COST_CELL, true, class(1), true, COST_GOAL), 8.5);
        let six = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(six.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 1.0);
    }

    /// 0x00A45B89-0x00A45BB3: for class 0 a ring counter of 1, 2 or 3 adds a flat 3 (`CellRingCounter` 0x00A49240 answers 0
    /// or 1, times the weight 3.0 at 0x00C1CDE8).
    #[test]
    fn cost_0x00a45aa0_class_zero_pays_a_flat_three_on_any_ring_count() {
        for ring in 1..=3u8 {
            let g = cost_grid(&[(COST_CELL, ring << 6)]);
            assert_eq!(
                g.step_cost(COST_CELL, false, class(0), true, COST_GOAL),
                4.0,
                "ring {ring}"
            );
            assert_eq!(
                g.step_cost(COST_CELL, true, class(0), true, COST_GOAL),
                4.5,
                "ring {ring}"
            );
        }
    }

    /// The +0xC0 branch (0x00A45B65) never reads the ring: a class != 0 mover pays nothing for it.
    #[test]
    fn cost_0x00a45aa0_other_class_pays_nothing_for_the_ring() {
        for ring in 1..=3u8 {
            let g = cost_grid(&[(COST_CELL, ring << 6)]);
            assert_eq!(
                g.step_cost(COST_CELL, false, class(1), true, COST_GOAL),
                1.0,
                "ring {ring}"
            );
        }
    }

    /// 0x00A45BB7-0x00A45BC0: kind 7 adds 8 (0x00B1B7C8) for either class.
    #[test]
    fn cost_0x00a45aa0_kind_seven_pays_eight_for_either_class() {
        let g = cost_grid(&[(COST_CELL, KIND_DOOR)]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, true, COST_GOAL), 9.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, true, COST_GOAL), 9.5);
        }
    }

    /// 0x00A45BCA-0x00A45C4B: each diagonal neighbour of kind 8 and up adds 1 (an unsigned `JC` against 8); off the grid
    /// is kind 9 and counts; an orthogonal neighbour is never read.
    #[test]
    fn cost_0x00a45aa0_each_diagonal_wall_adds_one() {
        let (r, c) = COST_CELL;
        let diagonals = [(r + 1, c + 1), (r - 1, c - 1), (r + 1, c - 1), (r - 1, c + 1)];
        for n in 1..=4 {
            let cells: Vec<_> = diagonals[..n]
                .iter()
                .zip([8u8, 9, 15, 8])
                .map(|(&cell, kind)| (cell, kind))
                .collect();
            let g = cost_grid(&cells);
            assert_eq!(g.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0 + n as f32);
        }
        let orthogonal = cost_grid(&[((r + 1, c), 8), ((r - 1, c), 8), ((r, c + 1), 9), ((r, c - 1), 15)]);
        assert_eq!(orthogonal.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0);
        // The corner (0, 0) has three diagonals off the grid.
        let open = cost_grid(&[]);
        assert_eq!(open.step_cost((0, 0), false, class(0), true, COST_GOAL), 4.0);
    }

    /// 0x00A45C4F-0x00A45CA3: a diagonal neighbour of kind 7 adds 1, once however many there are; an orthogonal one adds
    /// nothing.
    #[test]
    fn cost_0x00a45aa0_any_diagonal_kind_seven_adds_one_once() {
        let (r, c) = COST_CELL;
        let one = cost_grid(&[((r - 1, c + 1), KIND_DOOR)]);
        assert_eq!(one.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 2.0);
        let all = cost_grid(&[
            ((r + 1, c + 1), KIND_DOOR),
            ((r - 1, c - 1), KIND_DOOR),
            ((r + 1, c - 1), KIND_DOOR),
            ((r - 1, c + 1), KIND_DOOR),
        ]);
        assert_eq!(all.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 2.0);
        let orthogonal = cost_grid(&[((r + 1, c), KIND_DOOR), ((r, c - 1), KIND_DOOR)]);
        assert_eq!(orthogonal.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0);
    }

    /// 0x00A45CA7-0x00A45CBF: a placeable counter (bits 4-5, 0x00A49160) of 1 to 3 adds 2 (0x00AE7108), for either class.
    #[test]
    fn cost_0x00a45aa0_a_placeable_counter_adds_two() {
        for count in 1..=3u8 {
            let g = cost_grid(&[(COST_CELL, count << 4)]);
            for m in [class(0), class(1)] {
                assert_eq!(
                    g.step_cost(COST_CELL, false, m, true, COST_GOAL),
                    3.0,
                    "counter {count}"
                );
            }
        }
    }

    /// The charges add up: a kind 6 cell with the ring and a placeable counter, a diagonal wall and a diagonal kind 7 is
    /// 1 + 7 + 3 + 1 + 1 + 2 for class 0; a kind 7 cell with all the same is 1 + 8 + 3 + 1 + 1 + 2.
    #[test]
    fn cost_0x00a45aa0_charges_add_together() {
        let (r, c) = COST_CELL;
        let around = [((r + 1, c + 1), 8u8), ((r - 1, c - 1), KIND_DOOR)];
        let mut cells = vec![(COST_CELL, 6 | 0x10 | 0x40)];
        cells.extend(around);
        let g = cost_grid(&cells);
        assert_eq!(g.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 15.0);
        assert_eq!(g.step_cost(COST_CELL, true, class(0), true, COST_GOAL), 15.5);
        // Class != 0 on the same cell: no stamp, no ring.
        assert_eq!(g.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 5.0);
        let mut cells = vec![(COST_CELL, KIND_DOOR | 0x10 | 0x40)];
        cells.extend(around);
        let g = cost_grid(&cells);
        assert_eq!(g.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 16.0);
    }

    /// Writes a cell's whole byte: the kind in bits 0-3, the ring in 6-7.
    fn set_byte(g: &mut WalkGrid, (r, c): (i32, i32), byte: u8) {
        let i = (r * g.columns + c) as usize;
        g.bytes[i] = byte;
    }

    /// The four straight neighbours of [`FROM_CELL`], in GetSuccessors' order: east, west, south, north.
    fn straight_of_from() -> [(i32, i32); 4] {
        let (r, c) = FROM_CELL;
        [(r, c + 1), (r, c - 1), (r + 1, c), (r - 1, c)]
    }

    /// GetSuccessors (0x00A461A0): with the crowding filter off a straight neighbour is a successor exactly where `CanStep`
    /// (0x00A455C0) passes: open level ground, not a wall, not a step over half a metre.
    #[test]
    fn get_successors_0x00a461a0_a_straight_neighbour_is_one_exactly_where_can_step_passes() {
        let m = Mover::default();
        for to in straight_of_from() {
            let mut g = stepped_grid();
            assert!(g.can_step(FROM_CELL, to));
            assert!(g.step_ok(FROM_CELL, to, m, false));
            set_byte(&mut g, to, KIND_WALL);
            assert!(!g.can_step(FROM_CELL, to));
            assert!(!g.step_ok(FROM_CELL, to, m, false), "a wall at {to:?}");
            let mut g = stepped_grid();
            set_height(&mut g, to, 9);
            assert!(!g.can_step(FROM_CELL, to));
            assert!(!g.step_ok(FROM_CELL, to, m, false), "a step up at {to:?}");
        }
    }

    /// 0x00A461EE-0x00A46200 and its like for every neighbour: with the filter on, a neighbour whose ring counter is 1, 2 or
    /// 3 is refused.
    #[test]
    fn get_successors_0x00a461a0_with_the_filter_on_a_crowded_neighbour_is_refused() {
        let m = wide_mover(&stepped_grid());
        for to in straight_of_from() {
            for ring in 1..=3u8 {
                let mut g = stepped_grid();
                set_byte(&mut g, to, ring << 6);
                assert!(g.can_step(FROM_CELL, to));
                assert!(!g.step_ok(FROM_CELL, to, m, true), "ring {ring} at {to:?}");
            }
        }
    }

    /// 0x00A461F2: with the filter byte (+4) 0 the `JZ` jumps past `CellRingCounter` (0x00A461F9) to the push (0x00A46202), so
    /// a crowded neighbour that passes `CanStep` is a successor.
    #[test]
    fn get_successors_0x00a461a0_with_the_filter_off_a_crowded_neighbour_is_accepted() {
        let m = wide_mover(&stepped_grid());
        for to in straight_of_from() {
            for ring in 1..=3u8 {
                let mut g = stepped_grid();
                set_byte(&mut g, to, ring << 6);
                assert!(g.step_ok(FROM_CELL, to, m, false), "ring {ring} at {to:?}");
            }
        }
        // A narrow mover is never filtered (the byte +4 is the wide mover's).
        let mut g = stepped_grid();
        set_byte(&mut g, EAST_CELL, 1 << 6);
        assert!(g.step_ok(FROM_CELL, EAST_CELL, Mover::default(), true));
    }

    /// 0x00A46343-0x00A46462: a diagonal needs both its straight neighbours accepted; a wall on one refuses the two
    /// diagonals beside it and leaves the other two.
    #[test]
    fn get_successors_0x00a461a0_a_wall_beside_a_diagonal_refuses_it() {
        let (r, c) = FROM_CELL;
        let m = Mover::default();
        let mut g = stepped_grid();
        set_byte(&mut g, (r, c + 1), KIND_WALL);
        assert!(g.can_step(FROM_CELL, (r + 1, c + 1)));
        assert!(!g.step_ok(FROM_CELL, (r + 1, c + 1), m, false));
        assert!(!g.step_ok(FROM_CELL, (r - 1, c + 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c - 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r - 1, c - 1), m, false));
        let mut g = stepped_grid();
        set_byte(&mut g, (r - 1, c), KIND_WALL);
        assert!(!g.step_ok(FROM_CELL, (r - 1, c - 1), m, false));
        assert!(!g.step_ok(FROM_CELL, (r - 1, c + 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c - 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c + 1), m, false));
    }

    /// The flags +0x11, +0x13, +0x15 and +0x16 (0x00A4622F, 0x00A46288, 0x00A462E0, 0x00A4633E): a straight neighbour of
    /// kind 7 is itself a successor but refuses the two diagonals beside it.
    #[test]
    fn get_successors_0x00a461a0_a_kind_seven_neighbour_is_taken_but_refuses_its_diagonals() {
        let (r, c) = FROM_CELL;
        let m = Mover::default();
        for (side, beside, away) in [
            (
                (r, c + 1),
                [(r - 1, c + 1), (r + 1, c + 1)],
                [(r - 1, c - 1), (r + 1, c - 1)],
            ),
            (
                (r, c - 1),
                [(r - 1, c - 1), (r + 1, c - 1)],
                [(r - 1, c + 1), (r + 1, c + 1)],
            ),
            (
                (r + 1, c),
                [(r + 1, c - 1), (r + 1, c + 1)],
                [(r - 1, c - 1), (r - 1, c + 1)],
            ),
            (
                (r - 1, c),
                [(r - 1, c - 1), (r - 1, c + 1)],
                [(r + 1, c - 1), (r + 1, c + 1)],
            ),
        ] {
            let mut g = stepped_grid();
            set_byte(&mut g, side, KIND_DOOR);
            assert!(g.step_ok(FROM_CELL, side, m, false), "{side:?} is taken");
            for d in beside {
                assert!(g.can_step(FROM_CELL, d));
                assert!(!g.step_ok(FROM_CELL, d, m, false), "{d:?} beside {side:?}");
            }
            for d in away {
                assert!(g.step_ok(FROM_CELL, d, m, false), "{d:?} away from {side:?}");
            }
        }
    }

    /// With the filter on, a crowded straight neighbour is not accepted, so the diagonals beside it are refused though they
    /// are not crowded; with the filter off they are taken.
    #[test]
    fn get_successors_0x00a461a0_a_crowded_neighbour_refuses_its_diagonals_under_the_filter() {
        let (r, c) = FROM_CELL;
        let m = wide_mover(&stepped_grid());
        let mut g = stepped_grid();
        set_byte(&mut g, (r + 1, c), 1 << 6);
        assert!(!g.step_ok(FROM_CELL, (r + 1, c - 1), m, true));
        assert!(!g.step_ok(FROM_CELL, (r + 1, c + 1), m, true));
        assert!(g.step_ok(FROM_CELL, (r - 1, c - 1), m, true));
        assert!(g.step_ok(FROM_CELL, (r + 1, c - 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c + 1), m, false));
    }

    /// 0x00A46362-0x00A46380 and its like: a diagonal whose straight neighbours are both taken still needs `CanStep` onto
    /// itself and, with the filter on, no ring of its own.
    #[test]
    fn get_successors_0x00a461a0_a_diagonal_passes_its_own_tests() {
        let (r, c) = FROM_CELL;
        let diagonal = (r + 1, c + 1);
        let m = wide_mover(&stepped_grid());
        let mut g = stepped_grid();
        set_byte(&mut g, diagonal, KIND_WALL);
        assert!(g.step_ok(FROM_CELL, (r + 1, c), m, true) && g.step_ok(FROM_CELL, (r, c + 1), m, true));
        assert!(!g.step_ok(FROM_CELL, diagonal, m, false));
        let mut g = stepped_grid();
        set_height(&mut g, diagonal, 9);
        assert!(!g.step_ok(FROM_CELL, diagonal, m, false));
        for ring in 1..=3u8 {
            let mut g = stepped_grid();
            set_byte(&mut g, diagonal, ring << 6);
            assert!(!g.step_ok(FROM_CELL, diagonal, m, true), "ring {ring}");
            assert!(g.step_ok(FROM_CELL, diagonal, m, false), "ring {ring}, filter off");
        }
    }

    /// The push_back order (0x00A4621C to 0x00A464B9): east, west, south, north. The fine search keeps the first pushed
    /// node of the smallest heuristic, so where two dead-end neighbours tie for nearest a walled-off goal, the leg ends
    /// on the one listed first.
    #[test]
    fn get_successors_0x00a461a0_lists_east_west_south_north() {
        let (r, c) = FROM_CELL;
        let (east, west, south, north) = ((r, c + 1), (r, c - 1), (r + 1, c), (r - 1, c));
        // (the goal, the two open neighbours, the one listed first)
        for (goal, open, first) in [
            ((r - 1, c + 1), [east, north], east),
            ((r - 1, c - 1), [west, north], west),
            ((r + 1, c + 1), [east, south], east),
            ((r + 1, c - 1), [west, south], west),
        ] {
            let mut g = stepped_grid();
            for row in 0..STEP_SIDE {
                for column in 0..STEP_SIDE {
                    set_byte(&mut g, (row, column), KIND_WALL);
                }
            }
            for cell in [FROM_CELL, open[0], open[1]] {
                set_byte(&mut g, cell, 0);
            }
            let found = g.fine_search(FROM_CELL, goal, Mover::default(), true);
            assert_eq!(found, Some((vec![FROM_CELL, first], false)), "goal {goal:?}");
        }
    }

    /// Fixture: the StampPatch tests' grid side, 10 cells of 0.5 m.
    const PATCH_SIDE: i32 = 10;
    /// Fixture: a place whose patch cell (row r, column c) lies over level cell (4 + r, 4 + c) unturned.
    const PATCH_AT: Vec2 = Vec2::new(2.0, 2.0);
    /// Fixture: a place far below the grid's base, every patch cell over level cell (0, 0).
    const PATCH_BELOW: Vec2 = Vec2::new(-5.0, -5.0);
    /// Fixture: a stamping placeable.
    const PATCH_OWNER: u32 = 1;

    /// A patch of 0.5 m cells, padded a quarter, from the origin, its bytes row by row.
    fn stamp_patch(columns: i32, rows: i32, cells: Vec<u8>) -> WalkPatch {
        WalkPatch {
            columns,
            rows,
            cells,
            ..one_cell_patch()
        }
    }

    /// An open level grid with the bytes given at row 4, from column 4.
    fn patch_level(row_four: &[u8]) -> WalkGrid {
        let mut bytes = vec![0u8; (PATCH_SIDE * PATCH_SIDE) as usize];
        for (i, b) in row_four.iter().enumerate() {
            bytes[(4 * PATCH_SIDE + 4) as usize + i] = *b;
        }
        make(bytes, PATCH_SIDE)
    }

    /// 0x00A46CFA-0x00A46D08: a level grid of no columns or rows takes nothing, in either mode.
    #[test]
    fn stamp_patch_0x00a46cc0_an_empty_grid_takes_nothing() {
        let patch = stamp_patch(1, 1, vec![KIND_WALL]);
        let mut g = make(Vec::new(), 0);
        g.stamp(PATCH_OWNER, &patch, Vec2::ZERO, Vec2::Y);
        g.unstamp(PATCH_OWNER, &patch, Vec2::ZERO, Vec2::Y);
        assert!(g.same_bytes(&make(Vec::new(), 0)));
    }

    /// Each patch cell's point (CellPosition 0x00A49B70: index x cell + padding + base) moved to the place, its level
    /// cell by RowOfPoint/ColumnOfPoint: patch column c over level column 4 + c, patch row r over level row 4 + r.
    #[test]
    fn stamp_patch_0x00a46cc0_puts_each_patch_cell_over_its_level_cell() {
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(2, 2, vec![1, 2, 3, 4]), PATCH_AT, Vec2::Y);
        assert_eq!([g.kind(4, 4), g.kind(4, 5), g.kind(5, 4), g.kind(5, 5)], [1, 2, 3, 4]);
        assert_eq!(g.kind(3, 4), 0);
        assert_eq!(g.kind(4, 6), 0);
    }

    /// Column by column, row by row within (+0x20 outer, +0x24 inner), and a point below the base read as row and
    /// column 0 (0x00A49410, 0x00A49440): every patch cell lands on (0, 0) and the last visited writes last.
    #[test]
    fn stamp_patch_0x00a46cc0_visits_columns_outer_rows_inner_and_clamps_below_the_base() {
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(2, 1, vec![2, 3]), PATCH_BELOW, Vec2::Y);
        assert_eq!(g.kind(0, 0), 3, "column 1 is written after column 0");
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(1, 2, vec![3, 2]), PATCH_BELOW, Vec2::Y);
        assert_eq!(g.kind(0, 0), 2, "row 1 is written after row 0");
        // The first wall written stops the rest: (row 1, column 0), a 9, is visited before (row 0, column 1), an 8,
        // column by column; row by row the 8 would come first.
        let mut g = patch_level(&[]);
        g.stamp(
            PATCH_OWNER,
            &stamp_patch(2, 2, vec![1, KIND_WALL, OFF_GRID, 2]),
            PATCH_BELOW,
            Vec2::Y,
        );
        assert_eq!(g.kind(0, 0), OFF_GRID);
    }

    /// FromTo (0x004EDF80) from +y to the facing, then RotateVector (0x004CB6D0): +x takes the patch's local (x, y) to
    /// (y, -x); -y is the half turn about +z.
    #[test]
    fn stamp_patch_0x00a46cc0_turns_the_patch_from_plus_y_to_the_facing() {
        let patch = stamp_patch(2, 1, vec![2, 3]);
        // (0.25, 0.25) and (0.75, 0.25) turned to +x are (0.25, -0.25) and (0.25, -0.75): from (2, 2), cells (3, 4), (2, 4).
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::X);
        assert_eq!([g.kind(3, 4), g.kind(2, 4)], [2, 3]);
        assert_eq!([g.kind(4, 4), g.kind(4, 5)], [0, 0]);
        // A half turn: (-0.25, -0.25) and (-0.75, -0.25), cells (3, 3) and (3, 2).
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &patch, PATCH_AT, -Vec2::Y);
        assert_eq!([g.kind(3, 3), g.kind(3, 2)], [2, 3]);
        // The facing's length does not matter.
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::X * 3.0);
        assert_eq!([g.kind(3, 4), g.kind(2, 4)], [2, 3]);
    }

    /// FromTo makes a facing of no length unit as +x (`Vector3::normalized_or_x_axis`): the patch turned as for +x, not
    /// left as it is.
    #[test]
    fn stamp_patch_0x00a46cc0_a_zero_facing_turns_as_plus_x() {
        let patch = stamp_patch(2, 1, vec![2, 3]);
        let mut zero = patch_level(&[]);
        zero.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::ZERO);
        let mut x = patch_level(&[]);
        x.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::X);
        assert!(zero.same_bytes(&x));
        assert_eq!([zero.kind(3, 4), zero.kind(2, 4)], [2, 3]);
        assert_eq!(zero.kind(4, 4), 0);
    }

    /// Mode 0 (0x00A46DFD-0x00A46E22): a level cell of kind under 8 takes the patch cell's low four bits (SetCellKind
    /// 0x00A49550 keeps the level byte's high four); one of 8 or more is left.
    #[test]
    fn stamp_patch_0x00a46cc0_mode_0_writes_the_patch_kind_under_8_only() {
        let high = 0xC0;
        let mut g = patch_level(&[high | KIND_DOOR, high | KIND_WALL, high | 0x0F, high]);
        g.stamp(
            PATCH_OWNER,
            &stamp_patch(4, 1, vec![2, 3, 4, 0x10 | 5]),
            PATCH_AT,
            Vec2::Y,
        );
        let want = patch_level(&[high | 2, high | KIND_WALL, high | 0x0F, high | 5]);
        assert!(g.same_bytes(&want));
    }

    /// Mode 0 takes the patch cells one after another: a kind of 8 written by one is not written over by a later one
    /// on the same level cell.
    #[test]
    fn stamp_patch_0x00a46cc0_mode_0_a_wall_written_stops_later_cells() {
        let mut g = patch_level(&[]);
        g.stamp(
            PATCH_OWNER,
            &stamp_patch(2, 1, vec![KIND_WALL, 3]),
            PATCH_BELOW,
            Vec2::Y,
        );
        assert_eq!(g.kind(0, 0), KIND_WALL);
    }

    /// Mode 1 (0x00A46DDF-0x00A46DF9): a level cell of kind 8 or 7 is made 1, its high four bits kept, whatever the
    /// patch holds; any other kind is left.
    #[test]
    fn stamp_patch_0x00a46cc0_mode_1_opens_7_and_8_to_1() {
        let high = 0x40;
        let mut g = patch_level(&[high | KIND_DOOR, high | KIND_WALL, high | 6, OFF_GRID, high | 0x0F]);
        g.unstamp(PATCH_OWNER, &stamp_patch(5, 1, vec![KIND_WALL; 5]), PATCH_AT, Vec2::Y);
        let want = patch_level(&[high | 1, high | 1, high | 6, OFF_GRID, high | 0x0F]);
        assert!(g.same_bytes(&want));
    }

    /// The patch's CellKind (0x00A49070 at 0x00A46E18): a patch with no cell bytes (`TEST ESI, ESI` at 0x00A49074) reads
    /// 9 for every cell, which mode 0 writes.
    #[test]
    fn stamp_patch_0x00a46cc0_a_patch_cell_with_no_byte_reads_9() {
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(2, 1, Vec::new()), PATCH_AT, Vec2::Y);
        assert_eq!([g.kind(4, 4), g.kind(4, 5)], [OFF_GRID, OFF_GRID]);
        assert_eq!(g.kind(4, 6), 0);
    }

    /// `RelaxOpenNode` (0x00A533C0) notes the current node as the relaxed node's parent (0x00A5341C): B, pushed from S at
    /// 10, is reached through A at 2, so G, pushed from B after, runs back through A.
    #[test]
    fn relax_open_node_0x00a533c0_notes_the_current_node_as_parent() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![b, a],
                n if n == a => vec![b],
                n if n == b => vec![g],
                _ => vec![],
            },
            |x, y| if x == s && y == b { 10.0 } else { 1.0 },
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, a, b, g]));
    }

    /// `AbstractSearch::Search` (0x00A53440) relaxes only open nodes (`RelaxOpenNode` 0x00A533C0): A, popped at g 1, is
    /// closed, and B's way to it at g 0 found later does not reopen it, so G is reached through S and A alone.
    #[test]
    fn relax_open_node_0x00a533c0_does_not_reopen_a_closed_node() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![a, b],
                n if n == a => vec![g],
                n if n == b => vec![a],
                _ => vec![],
            },
            |x, y| match (x, y) {
                (x, y) if x == s && y == a => 1.0,
                (x, _) if x == a => 100.0,
                _ => 0.0,
            },
            |n| if n == b { 10.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, a, g]));
    }

    /// `RelaxOpenNode` (0x00A533C0) writes the parent only past the compare (the `JP` at 0x00A53408 skips 0x00A5341C): B,
    /// open from S at g 1, is reached again from A at g 6, which is not lower, so G's route still runs back through S and B.
    #[test]
    fn relax_open_node_0x00a533c0_keeps_the_parent_of_a_node_not_relaxed() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![b, a],
                n if n == a => vec![b],
                n if n == b => vec![g],
                _ => vec![],
            },
            |x, y| if x == a && y == b { 5.0 } else { 1.0 },
            |n| if n == b { 10.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// Cells one king's step apart.
    fn adjacent(a: (i32, i32), b: (i32, i32)) -> bool {
        (a.0 - b.0).abs().max((a.1 - b.1).abs()) == 1
    }

    /// RunLeg (0x00A4D339 to 0x00A4D3A5) steps the route index past a node whose entrance cell is kind 8 or more, so
    /// with walls on the entrances (2, 7) and (2, 12) the first leg runs to (2, 17) and the search reaches the goal.
    /// Aimed at the walls, two legs in a row would fall short and give up. The route's last leg runs to the goal's own
    /// cell, not block 4's entrance (2, 22).
    #[test]
    fn run_leg_0x00a4d1f0_skips_a_node_whose_entrance_cell_is_a_wall_and_aims_the_last_leg_at_the_goal() {
        let mut g = row_of_blocks();
        g.set_kind(2, 7, KIND_WALL);
        g.set_kind(2, 12, KIND_WALL);
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
        assert_eq!(found.cells.last(), Some(&(2, 23)));
        assert!(!found.cells.contains(&(2, 7)) && !found.cells.contains(&(2, 12)));
    }

    /// Each leg starts from P+0x28, the cell where the last leg's commit stopped (0x00A4D324, 0x00A4D758). AppendCellPath
    /// appends a later leg's start cell and never a leg's end cell, so the cells walked are one chain of king's steps
    /// from the start, with no cell twice.
    #[test]
    fn run_leg_0x00a4d1f0_each_leg_starts_where_the_last_ones_commit_stopped() {
        let g = row_of_blocks();
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete);
        assert_eq!(found.cells.first(), Some(&(2, 1)));
        for w in found.cells.windows(2) {
            assert!(adjacent(w[0], w[1]), "{:?}", found.cells);
        }
        let mut seen = found.cells.clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), found.cells.len(), "{:?}", found.cells);
    }

    /// An end off the grid (-1 from ColumnOfPoint or RowOfPoint, 0x00A4D3C3 to 0x00A4D3ED) answers 5: no route, on a grid
    /// with a coarse level and on one without.
    #[test]
    fn run_leg_0x00a4d1f0_an_end_off_the_grid_is_no_path() {
        let g = row_of_blocks();
        assert!(g.search_route((2, 1), (2, 30), Mover::default()).is_none());
        assert!(g.search_route((-1, 1), (2, 23), Mover::default()).is_none());
        let flat = make(vec![0u8; 625], 25);
        assert!(flat.search_route((2, 1), (2, 30), Mover::default()).is_none());
    }

    /// A leg whose path holds a shut door's cell answers 6 (0x00A4D6EC to 0x00A4D726). It notes the cell's CellPosition
    /// (0x00A49B70) as the barred position, adds no path, and clears the active byte. So the next call finds no search
    /// under way and starts again from the setup's 4, not with a leg.
    #[test]
    fn run_leg_0x00a4d1f0_a_shut_doors_cell_answers_6_at_its_cell_position_and_clears_the_search() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, KIND_WALL);
        }
        g.set_kind(2, 8, KIND_DOOR);
        g.set_kind(3, 8, KIND_DOOR);
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut search, mut rng) = (None, Randoms::default());
        let mut barred = None;
        for _ in 0..50 {
            let answer = g
                .request(
                    &mut search,
                    a,
                    b,
                    Mover::default(),
                    None,
                    &|_| false,
                    None,
                    None,
                    &mut rng,
                )
                .answer;
            match answer {
                Answer::Searching | Answer::Path { done: false, .. } => {}
                Answer::Barred(at) => {
                    barred = Some(at);
                    break;
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(barred, Some(g.cell_position(2, 8).xy()));
        let next = g
            .request(
                &mut search,
                a,
                b,
                Mover::default(),
                None,
                &|_| false,
                None,
                None,
                &mut rng,
            )
            .answer;
        assert_eq!(next, Answer::Searching, "the setup's call again");
    }

    /// The first leg's points start with the exact start (0x00A4D764, the path empty). A last leg that reaches the goal
    /// adds the exact goal after its smoothing (0x00A4D86C), not the goal cell's middle.
    #[test]
    fn run_leg_0x00a4d1f0_the_path_starts_at_the_exact_start_and_a_reached_goal_ends_it_exactly() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, KIND_WALL);
        }
        g.set_kind(20, 8, 1);
        let (a, b) = (
            g.centre(2, 1).xy() + Vec2::new(0.1, 0.05),
            g.centre(2, 23).xy() - Vec2::new(0.05, 0.1),
        );
        let route = g.find_route(a, b, Mover::default()).expect("a route");
        assert!(route.barred.is_none() && route.points.len() > 2, "{:?}", route.points);
        assert_eq!(route.points.first().map(|p| p.xy()), Some(a));
        assert_eq!(route.points.last().map(|p| p.xy()), Some(b));
    }

    /// When the route's last leg falls short of the goal (here walled in), the search ends (flag +1, 0x00A4D891) and
    /// adds no point: the exact goal only follows a leg that reached it (0x00A4D868), and AppendCellPath never appends
    /// the leg's end cell. The path ends at the cell before the node the fine search kept.
    #[test]
    fn run_leg_0x00a4d1f0_a_last_leg_short_of_the_goal_ends_the_path_with_no_point_for_its_end() {
        let mut g = row_of_blocks();
        for r in 1..=3 {
            for c in 22..=24 {
                if (r, c) != (2, 23) {
                    g.set_kind(r, c, KIND_WALL);
                }
            }
        }
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none());
        let kept = *found.cells.last().expect("cells");
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let route = g.find_route(a, b, Mover::default()).expect("a path");
        let last = route.points.last().expect("points").xy();
        assert_ne!(last, b);
        assert_ne!(last, g.cell_position(kept.0, kept.1).xy(), "{:?}", route.points);
        assert!(adjacent(g.cell_of(last), kept), "{last:?} {kept:?}");
    }

    /// A leg short of its end, not the route's last, counts a failure (0x00A4D81F). The second in a row gives up
    /// (flag +1 with the count over 1) and adds no point: the path ends with the last cell the first leg appended,
    /// before the node it kept by the wall across column 6.
    #[test]
    fn run_leg_0x00a4d1f0_two_short_legs_give_up_with_no_point_for_the_kept_node() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 6, KIND_WALL);
        }
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none());
        let kept = *found.cells.last().expect("cells");
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let route = g.find_route(a, b, Mover::default()).expect("a path");
        let last = route.points.last().expect("points").xy();
        assert_ne!(last, g.cell_position(kept.0, kept.1).xy(), "{:?}", route.points);
        assert!(adjacent(g.cell_of(last), kept), "{last:?} {kept:?}");
    }

    /// Once the route's last leg has run, the search is ended and no leg runs again (the head's index check at
    /// 0x00A4D248). The goal's cell is walked once, at the end.
    #[test]
    fn run_leg_0x00a4d1f0_after_the_last_leg_no_leg_runs_again() {
        let g = row_of_blocks();
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete);
        assert_eq!(
            found.cells.iter().filter(|&&c| c == (2, 23)).count(),
            1,
            "{:?}",
            found.cells
        );
        assert_eq!(found.cells.last(), Some(&(2, 23)));
    }

    /// `AbstractSearch::Search` (0x00A534FA, 0x00A53610): the start popped first is the goal, and the route is that node
    /// alone. No neighbour is asked for.
    #[test]
    fn abstract_search_0x00a53440_a_start_that_is_the_goal_is_its_own_route() {
        let s = (4, 1);
        let asked = std::cell::Cell::new(0);
        let route = coarse_astar(
            s,
            s,
            |_| {
                asked.set(asked.get() + 1);
                vec![(5, 0)]
            },
            |_, _| 1.0,
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s]));
        assert_eq!(asked.get(), 0);
    }

    /// `AbstractSearch::Search` (0x00A535E9 to 0x00A535F2, 0x00A53621): an open list that runs empty before the goal is
    /// popped is no route.
    #[test]
    fn abstract_search_0x00a53440_an_open_list_run_empty_is_no_route() {
        let (s, a, g) = ((0, 0), (1, 0), (2, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a] } else { vec![s] },
            |_, _| 1.0,
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, None);
    }

    /// `AbstractSearch::Search` restarts the stopwatch at the call (0x00A53451). After each neighbour, a closed one too,
    /// it stops with no route when the limit is under the time elapsed (`FCOMPP`, `TEST AH, 5; JNP` at 0x00A535C5 to
    /// 0x00A535D0: ordered `limit < elapsed`), with nodes still open. Here the clock reads one second later at each look,
    /// the start at 0. S's neighbour A is checked at 1 s; A's neighbours S (closed) at 2 s and G at 3 s.
    #[test]
    fn abstract_search_0x00a53440_stops_when_the_limit_is_under_the_time_elapsed() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let (s, a, g) = ((0, 0), (1, 0), (2, 0));
        let run = |budget: Option<f32>| {
            let ticks = Arc::new(AtomicU64::new(0));
            let clock = Clock::new(move || ticks.fetch_add(1, Ordering::SeqCst) as f64);
            coarse_astar(
                s,
                g,
                |n| if n == s { vec![a] } else { vec![s, g] },
                |_, _| 1.0,
                |_| 0.0,
                budget,
                &clock,
            )
        };
        let whole = Some(vec![s, a, g]);
        assert_eq!(run(None), whole, "no limit");
        assert_eq!(run(Some(3.0)), whole, "3 s is not under 3 s elapsed");
        assert_eq!(run(Some(2.0)), None, "out at G's look, 3 s");
        assert_eq!(
            run(Some(1.0)),
            None,
            "out at the closed S's look, 2 s, with G not yet seen"
        );
        assert_eq!(run(Some(0.5)), None, "out at the first look");
        assert_eq!(run(Some(f32::NAN)), whole, "a NaN limit never stops it");
    }

    /// Fixture: the crowding counter (bits 6 and 7) set on every cell of a column, which a wide mover's fine search
    /// will not step onto while its filter is on.
    fn crowd_column(g: &mut WalkGrid, column: i32) {
        for r in 0..g.rows {
            let i = g.index(r, column).expect("on the grid");
            g.bytes[i] |= 0x40;
        }
    }

    /// The first leg of a wide mover is searched with the wide filter on (env+4, 0x00A4D40C) and falls short at a
    /// crowded column; the leg after a failed one has the penalties off instead (env+8, 0x00A4D3F9), the filter with
    /// them, and goes through. With no route nodes that second leg starts from the walk's start again (0x00A4D2E0), so
    /// the start's cell is walked twice. A narrow mover's first leg reaches.
    #[test]
    fn run_leg_0x00a4d1f0_the_leg_after_a_failed_one_is_searched_with_the_penalties_off_from_the_start_again() {
        let mut flat = make(vec![0u8; 625], 25);
        crowd_column(&mut flat, 12);
        let found = flat.search_route((2, 1), (2, 23), wide_mover(&flat)).expect("a search");
        assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
        assert_eq!(found.cells.last(), Some(&(2, 23)));
        assert_eq!(
            found.cells.iter().filter(|&&c| c == (2, 1)).count(),
            2,
            "{:?}",
            found.cells
        );
        let narrow = flat.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(narrow.complete);
        assert_eq!(narrow.cells.iter().filter(|&&c| c == (2, 1)).count(), 1);
    }

    /// A leg that reaches its end zeroes the failure count (0x00A4D857). A wide mover's legs fall short at the crowded
    /// columns 6 and 16, each followed by a leg with the penalties off that reaches; the two failures are not in a row,
    /// so the search does not give up and the last leg ends it at the goal.
    #[test]
    fn run_leg_0x00a4d1f0_a_leg_that_reaches_its_end_resets_the_failure_count() {
        let mut g = row_of_blocks();
        crowd_column(&mut g, 6);
        crowd_column(&mut g, 16);
        let found = g.search_route((2, 1), (2, 23), wide_mover(&g)).expect("a search");
        assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
        assert_eq!(found.cells.last(), Some(&(2, 23)));
    }

    /// The points as the legs add them, unsmoothed: the exact start (0x00A4D764), then the first leg's cells without the
    /// start's own (AppendCellPath with 1, 0x00A4D789), each later leg's from its start cell on (0x00A4D7DB), every
    /// cell at its CellPosition, one king's step from the last; the goal's cell is never among them, and the exact goal
    /// ends the path (0x00A4D86C).
    #[test]
    fn run_leg_0x00a4d1f0_the_legs_points_are_the_exact_start_then_each_cells_position_without_the_ends_cells() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, KIND_WALL);
        }
        g.set_kind(20, 8, 1);
        let (a, b) = (
            g.centre(2, 1).xy() + Vec2::new(0.1, 0.05),
            g.centre(2, 23).xy() - Vec2::new(0.05, 0.1),
        );
        let route = g
            .find_route_with(a, b, Mover::default(), false, None, &mut Randoms::default())
            .expect("a route");
        let points: Vec<Vec2> = route.points.iter().map(|p| p.xy()).collect();
        assert!(route.barred.is_none() && points.len() > 2, "{points:?}");
        assert_eq!(points.first(), Some(&a));
        assert_eq!(points.last(), Some(&b));
        let cells: Vec<(i32, i32)> = points[1..points.len() - 1].iter().map(|&p| g.cell_of(p)).collect();
        for (&p, &(r, c)) in points[1..].iter().zip(&cells) {
            assert_eq!(p, g.cell_position(r, c).xy());
        }
        assert!(!cells.contains(&(2, 1)) && !cells.contains(&(2, 23)), "{cells:?}");
        let mut chain = vec![(2, 1)];
        chain.extend(&cells);
        chain.push((2, 23));
        for w in chain.windows(2) {
            assert!(adjacent(w[0], w[1]), "{chain:?}");
        }
    }

    /// What `walk_segment` asks of its host for one segment: the point GroundHeight is asked at, and the cast's two
    /// ends. `ground` is GroundHeight's answer (none: its found flag clear); the cast meets nothing.
    fn walk_segment_asks(
        from: [f32; 3],
        to: [f32; 3],
        lift: f32,
        clearance: f32,
        ground: Option<f32>,
    ) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let mut asked = None;
        let mut cast = None;
        let clear = walk_segment(
            from,
            to,
            lift,
            clearance,
            |at| {
                asked = Some(at);
                ground
            },
            |a, b| {
                cast = Some((a, b));
                true
            },
        );
        assert!(clear);
        let (a, b) = cast.expect("one cast");
        (asked.expect("one ground query"), a, b)
    }

    /// `CCArea::WalkSegment` 0x00685790, 0x006857F4..0x0068580E: the cast starts at the start point, x and y as given
    /// and z raised by the lift, here the lift RequestPath passes.
    #[test]
    fn walk_segment_starts_at_the_start_raised_by_the_lift() {
        let (_, start, _) = walk_segment_asks([1.0, 2.0, 3.0], [9.0, 8.0, 3.0], WALK_SEGMENT_LIFT, 1.0, None);
        assert_eq!(start, [1.0, 2.0, 3.0 + WALK_SEGMENT_LIFT]);
        let (_, start, _) = walk_segment_asks([1.0, 2.0, -4.0], [9.0, 8.0, 3.0], 0.25, 1.0, Some(7.0));
        assert_eq!(start, [1.0, 2.0, -3.75]);
    }

    /// 0x00685812..0x0068581C: GroundHeight is asked at the end's x and y, its z raised by twice the lift.
    #[test]
    fn walk_segment_asks_the_ground_twice_the_lift_over_its_end() {
        let (asked, ..) = walk_segment_asks([1.0, 2.0, 3.0], [9.0, 8.0, 5.0], WALK_SEGMENT_LIFT, 1.0, None);
        assert_eq!(asked, [9.0, 8.0, 5.0 + 2.0 * WALK_SEGMENT_LIFT]);
        let (asked, ..) = walk_segment_asks([1.0, 2.0, 3.0], [9.0, 8.0, 5.0], 2.0, 1.0, Some(0.0));
        assert_eq!(asked, [9.0, 8.0, 9.0]);
    }

    /// 0x00685825, 0x00685832..0x00685840: where GroundHeight finds ground the end's z is the ground's plus the lift,
    /// below the end's own z or above it (the climb here within the clearance).
    #[test]
    fn walk_segment_ends_on_the_ground_under_its_end_raised_by_the_lift() {
        let (_, _, end) = walk_segment_asks([0.0, 0.0, 0.0], [9.0, 8.0, 0.0], WALK_SEGMENT_LIFT, 1.0, Some(-2.0));
        assert_eq!(end, [9.0, 8.0, -2.0 + WALK_SEGMENT_LIFT]);
        let (_, _, end) = walk_segment_asks([0.0, 0.0, 0.0], [9.0, 8.0, 0.0], WALK_SEGMENT_LIFT, 1.0, Some(0.75));
        assert_eq!(end, [9.0, 8.0, 0.75 + WALK_SEGMENT_LIFT]);
    }

    /// 0x00685829..0x0068583A: where GroundHeight's found flag stays clear the end's z is the end's own plus the
    /// lift, not the raised z the ground was asked at.
    #[test]
    fn walk_segment_ends_at_its_own_z_where_no_ground_is_met() {
        let (asked, _, end) = walk_segment_asks([0.0, 0.0, 4.0], [9.0, 8.0, 4.0], WALK_SEGMENT_LIFT, 1.0, None);
        assert_eq!(end, [9.0, 8.0, 4.0 + WALK_SEGMENT_LIFT]);
        assert_ne!(end[2], asked[2] + WALK_SEGMENT_LIFT);
    }

    /// 0x0068584D..0x00685871: an end over the start by more than the clearance is brought down to the start's z plus
    /// the clearance. Both compares are strict: an end exactly the clearance over the start, level with it or below
    /// it is kept, a lower end even with a clearance of 0 or less.
    #[test]
    fn walk_segment_caps_a_climb_over_the_clearance() {
        let end = |ground: f32, clearance: f32| {
            let (_, start, end) = walk_segment_asks([0.0, 0.0, 1.0], [9.0, 8.0, 1.0], 0.5, clearance, Some(ground));
            assert_eq!(start[2], 1.5);
            end
        };
        // Ground 4: the end is 4.5, 3 over the start.
        assert_eq!(end(4.0, 1.75), [9.0, 8.0, 3.25], "capped: start + clearance");
        assert_eq!(end(4.0, 0.0), [9.0, 8.0, 1.5], "clearance 0: level with the start");
        assert_eq!(end(4.0, 3.0), [9.0, 8.0, 4.5], "exactly the clearance over: kept");
        assert_eq!(end(4.0, 10.0), [9.0, 8.0, 4.5], "within the clearance: kept");
        assert_eq!(end(1.0, 0.0), [9.0, 8.0, 1.5], "level: kept");
        assert_eq!(end(-3.0, 0.0), [9.0, 8.0, -2.5], "below: kept");
        assert_eq!(end(-3.0, -8.0), [9.0, 8.0, -2.5], "below: kept whatever the clearance");
        // With no ground met the end's own z is capped the same way.
        let (_, _, own) = walk_segment_asks([0.0, 0.0, 1.0], [9.0, 8.0, 5.0], 0.5, 1.0, None);
        assert_eq!(own, [9.0, 8.0, 2.5]);
    }

    /// 0x0068587B..0x00685895: the cast is given the raised start and the computed end, the end's x and y as given,
    /// after the ground is asked (0x0068581C before 0x00685895), once each.
    #[test]
    fn walk_segment_casts_from_the_raised_start_to_the_computed_end() {
        let calls = std::cell::RefCell::new(Vec::new());
        walk_segment(
            [1.0, 2.0, 3.0],
            [-9.0, 8.0, 3.0],
            0.5,
            1.0,
            |_| {
                calls.borrow_mut().push("ground");
                Some(3.25)
            },
            |a, b| {
                calls.borrow_mut().push("cast");
                assert_eq!((a, b), ([1.0, 2.0, 3.5], [-9.0, 8.0, 3.75]));
                true
            },
        );
        assert_eq!(*calls.borrow(), ["ground", "cast"]);
    }

    /// 0x0068589A..0x00685902 and 0x0068590E: the answer is the cast's, clear (the exe's 1) where it meets nothing and
    /// not clear (its -1) where it meets anything.
    #[test]
    fn walk_segment_answers_whether_the_cast_meets_nothing() {
        let answer = |clear: bool| {
            walk_segment(
                [0.0; 3],
                [1.0, 0.0, 0.0],
                WALK_SEGMENT_LIFT,
                1.0,
                |_| None,
                |_, _| clear,
            )
        };
        assert!(answer(true));
        assert!(!answer(false));
    }
}
