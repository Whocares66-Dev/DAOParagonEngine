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
//! [`WalkGrid::find_route`] is RequestPath's order (0x0073EA80) over those. The search is the engine's own
//! shape (verified against the running game's walks, scratch survey in doors.rs): a coarse route over the
//! first level's block regions and a fine A* between each two of its points ([`WalkGrid::search_route`]); the
//! fine A* keeps the node nearest the goal where it fails, and two stretches in a row that fail end the search short
//! of the goal, as found; the second coarse level restricts and halves the first's search (see [`WalkGrid::coarse_route`]).
//! What is not matched: the heap's tie order, the engine's smoothing
//! of a stretch's tail, the fine search's time slice. Not ported: creature stamps (`PlaceObstacle`
//! 0x006A3BC0, so no cell is 5 or 6 in play and there is no own stamp to lift before the search,
//! LiftObstacle 0x00A627D0; [`Mover::class`] and the kind 5 and 6 tests are the hooks), the crowding
//! ring (bits 6 and 7, written by the same) and the physics rays (stand-ins are marked).

use bevy::prelude::*;
use daolib_sys::{Grid, GridLevel};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

/// The second coarse level's A* weighs its estimate: f = g + 1.2 h (0x00A53394, the double 0xAFEBC0).
const SUPER_WEIGHT: f32 = 1.2;

/// A second-level route of more than this many nodes confines the first level to its corridor (0x00A464D0).
const SUPER_MASK_OVER: usize = 5;

/// A second-level route of this many nodes or more is planned to its middle node only (0x00A4A080).
const SUPER_MIDPOINT_AT: usize = 26;

/// A cell's kind off the grid, as the engine answers it (0x00A49070).
const OFF_GRID: u8 = 9;

/// How far a goal that is not free is looked for free ground, back toward the start, in metres
/// (RequestPath 0x0073EA80, the constant at 0x00AE1998).
pub const GOAL_REACH: f32 = 2.0;

/// How far a start that is not free is looked for free ground, toward the goal, in metres
/// (RequestPath, the constant at 0x00AE7308).
pub const START_REACH: f32 = 5.0;

/// How far a party member's arrival is looked for a safe place (GetSafeLocation 0x0073E370 as
/// 0x006C73C0 calls it, the constant at 0x00AE72FC).
pub const ARRIVAL_REACH: f32 = 20.0;

/// The height step between cells above which no walk crosses, in metres (0x00B59324, 0x00B592B0,
/// 0x00B59314).
const STEP_HEIGHT: f32 = 0.5;

/// A mover as the pathfinder sees it: the controller's parameter at +4, its personal space (IsFree
/// reads `size * 0.5` as the radius), and its class byte (`creature+0xC90 != 0`), which says whose
/// creature stamps it minds: kind 5 for class 1, kind 6 for class 0. Paragon stamps no creatures
/// yet, so no cell is 5 or 6 in play and the class decides nothing until it does; the tests stamp by
/// hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mover {
    pub size: f32,
    pub class: u8,
}

impl Default for Mover {
    /// Stand-in size: about a human's personal space (inferred; the creature's own is not passed
    /// through yet).
    fn default() -> Self {
        Self { size: 0.5, class: 0 }
    }
}

/// What the melee-ring spot of a placeable depends on besides its patch ([`WalkGrid::use_spot`]): the user's
/// PersonalSpace, the placeable template's InteractRadius, and whether it is a door (`placeable_types.BaseType` 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseRing {
    pub personal_space: f32,
    pub interact: f32,
    pub door: bool,
    /// The spot's 5th argument (0x0074F240's `param_5`), set by ApproachMelee's second ask, after a walk to the first
    /// spot was barred (answer 6) by the placeable itself (0x007AA560 asks `(.., 1, 1)` instead of `(.., 1, 0)`): the
    /// line spot and the near side's are not tried and the far side's is, with its free and sight tests as ever (read
    /// 2026-10-20: with the argument set 0x0074F240 jumps past the line spot's and the near side's tests to the spot
    /// behind, 0x0074F4D3). So a user cut off from the near side by the door's own patch is sent round to the side it
    /// can reach. Where the placeable has no patch the line spot is the only spot and is skipped: the safe location
    /// about the placeable follows.
    pub retry: bool,
}

impl Mover {
    /// The kind of the stamp that is its own class's (0x00A469C0: `sete al; add al,5`).
    fn own_stamp(self) -> u8 {
        if self.class != 0 { 5 } else { 6 }
    }
}

/// A path as RequestPath answers it.
#[derive(Clone, Debug)]
pub struct Route {
    /// The points, the first the start the search used, the last the goal it used.
    pub points: Vec<Vec3>,
    /// Where the creature is to be put (SetPosition 0x00695540) before it walks: only a NearestFree
    /// hit for a start that was not free moves it; a fan search's hit changes the path's start alone.
    pub moved_start: Option<Vec2>,
    /// The engine's answer 6 (`PATH_ACTION_REQUIRED`): a stretch of the search has a cell of kind 7, a shut
    /// door's, on its path, which RequestPath refuses: the fine search's path builder (0x00A54EF0) looks along
    /// the path from its end for such a cell and keeps only it, and 0x00A4D1F0 answers 6 and notes the cell for it
    /// (a cell of kind 7 first on the path). The cell's middle, the one nearest the stretch's end; `points` is then
    /// empty, as the engine's path is cleared. The creature's PathBlocker (0x006A7E10) names the placeable over it
    /// ([`WalkGrid::stamper`]), the object the scripts are then told to use.
    pub barred: Option<Vec2>,
}

/// The host's random source for the fan search (0x0073DF70 uses the CRT's rand, seed 0x00C36C10):
/// SplitMix64 from the start's bits, so a start always fans the same way. Not the exe's generator:
/// the choices are not matched, only their kind.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 32) as u32
    }
}

#[derive(Clone, Debug)]
pub struct WalkGrid {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    /// The corner of cell (row 0, column 0), in the level's space (x, y).
    pub base: Vec2,
    bytes: Vec<u8>,
    /// AreaGridSoundData, a byte a cell: the footstep surface (low nibble) and the vegetation (high).
    sounds: Vec<i8>,
    heights: Vec<i16>,
    height_unit: f32,
    /// The pathfinder's coarse levels, for matching the engine's searches.
    pub levels: Vec<GridLevel>,
    /// The placeable whose patch last wrote each cell it stamped (a state's kind 7 or 8): what
    /// CCCreature::PathBlocker finds by a footprint holding the point (CCPlaceable::Covers).
    stampers: HashMap<(i32, i32), u32>,
}

impl WalkGrid {
    /// Reads the grid of a level's layout (`<level>.arl`).
    pub fn read(arl: &[u8]) -> daolib_sys::Result<Self> {
        let grid = Grid::parse(arl)?;
        Ok(Self {
            columns: grid.columns,
            rows: grid.rows,
            cell: grid.cell_size,
            base: Vec2::new(grid.base[0], grid.base[1]),
            bytes: grid.cells,
            sounds: grid.sounds,
            heights: grid.heights,
            height_unit: grid.height_unit,
            levels: grid.levels,
            stampers: HashMap::new(),
        })
    }

    fn index(&self, row: i32, column: i32) -> Option<usize> {
        (row >= 0 && column >= 0 && row < self.rows && column < self.columns)
            .then(|| (row * self.columns + column) as usize)
    }

    /// The sound byte of the cell a point is in (AreaGridSoundData: the low nibble the footstep
    /// surface, the high the vegetation); 0 off the grid and for the grid's -1 edge cells.
    pub fn sound_byte(&self, p: Vec2) -> u8 {
        let (row, column) = self.cell_of(p);
        self.index(row, column)
            .and_then(|i| self.sounds.get(i).copied())
            .filter(|b| *b >= 0)
            .map_or(0, |b| b as u8)
    }

    /// A cell's kind: its byte's low four bits, 9 off the grid (0x00A49070).
    pub fn kind(&self, row: i32, column: i32) -> u8 {
        self.index(row, column).map_or(OFF_GRID, |i| self.bytes[i] & 0x0F)
    }

    /// A cell's placeable counter, bits 4 and 5 (0x00A49160).
    fn placeable_counter(&self, row: i32, column: i32) -> u8 {
        self.index(row, column).map_or(0, |i| (self.bytes[i] >> 4) & 3)
    }

    /// A cell's crowding counter, bits 6 and 7 (0x00A49240, which answers whether it is set).
    fn crowd_counter(&self, row: i32, column: i32) -> u8 {
        self.index(row, column).map_or(0, |i| self.bytes[i] >> 6)
    }

    /// Open ground in the plain sense (kind under 5): for what is not the engine's own test, the
    /// overlay, the camera's stop and a first look for ground; a path, an end or a ring place asks
    /// [`WalkGrid::search`], [`WalkGrid::is_free`] and the rest instead.
    pub fn walkable(&self, row: i32, column: i32) -> bool {
        self.kind(row, column) < 5
    }

    /// A cell's height in metres.
    pub fn height(&self, row: i32, column: i32) -> f32 {
        self.index(row, column)
            .map_or(0.0, |i| f32::from(self.heights[i]) * self.height_unit)
    }

    /// The cell a point of the level (x, y) is in, as (row, column).
    pub fn cell_of(&self, p: Vec2) -> (i32, i32) {
        let local = (p - self.base) / self.cell;
        (local.y.floor() as i32, local.x.floor() as i32)
    }

    /// A cell's middle on the ground, in the level's space.
    pub fn centre(&self, row: i32, column: i32) -> Vec3 {
        let p = self.base + (Vec2::new(column as f32, row as f32) + 0.5) * self.cell;
        p.extend(self.height(row, column))
    }

    /// A cell's middle as IsFree takes it (0x00A49B70): off the grid the base corner, the function
    /// returning early with it.
    fn centre_of(&self, row: i32, column: i32) -> Vec2 {
        if self.index(row, column).is_some() {
            self.centre(row, column).truncate()
        } else {
            self.base
        }
    }

    /// The ground's height at a point: its cell's.
    pub fn ground(&self, p: Vec2) -> f32 {
        let (row, column) = self.cell_of(p);
        self.height(row, column)
    }

    /// The engine's IsFree (0x00A46FC0) for a mover of this personal space and the end test
    /// RequestPath and IsLocationSafe use (0x00A62A90: radius `size * 0.5`, no stamps, no counters).
    pub fn is_free(&self, p: Vec2, size: f32) -> bool {
        self.is_free_with(p, size * 0.5, false, false)
    }

    /// IsFree (0x00A46FC0) with its two flags: `stamps` counts kind 6 as blocking too (flagA), `crowd`
    /// a crowding count over 0 (flagB). The cells the box of the point +- `r` touches, indices
    /// floor((coord - base) / cell) (the exe's `(coord - base - 0.25) / cell + 0.5`, the same for
    /// 0.5 m cells), clamped to 0 below and not above, so cells off the grid read 9; a blocking cell
    /// blocks only if its middle is within `r` of the point, or within one cell of it. The height is
    /// not used. A grid of no cells answers free.
    pub fn is_free_with(&self, p: Vec2, r: f32, stamps: bool, crowd: bool) -> bool {
        if self.columns <= 0 || self.rows <= 0 || !p.is_finite() {
            return true;
        }
        let low = ((p - r - self.base) / self.cell).floor().max(Vec2::ZERO);
        let high = ((p + r - self.base) / self.cell).floor();
        for row in low.y as i32..=high.y as i32 {
            for column in low.x as i32..=high.x as i32 {
                let kind = self.kind(row, column);
                let blocked =
                    kind >= 8 || kind == 7 || (stamps && kind == 6) || (crowd && self.crowd_counter(row, column) > 0);
                if blocked {
                    let d = self.centre_of(row, column).distance(p);
                    if d <= r || d < self.cell {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// The straight-walk test (0x00A4BB80 through 0x00A46710/0x00A46760, flags 0 and 0): the segment
    /// sampled every half cell from the start, the start itself first. At each sample: the cell's
    /// placeable counter non-zero fails; then of the 3 by 3 cells about it, blocked are kind 8 and up,
    /// 7, kind 6 for a class 0 mover and kind 5 for any other. A wide mover (size over one cell)
    /// fails on any blocked cell; a narrow one fails if its own cell is blocked, or if a walk round
    /// the eight neighbours (12 steps) meets four unblocked in a row while some are blocked (a
    /// wall's side is refused, a pocket accepted; the ring's order and the wrap are inferred). A height
    /// step over 0.5 m between the cells of consecutive samples fails.
    pub fn direct(&self, from: Vec2, to: Vec2, m: Mover) -> bool {
        const RING: [(i32, i32); 8] = [(-1, -1), (-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1), (0, -1)];
        let wide = m.size > self.cell;
        let blocked = |r: i32, c: i32| {
            let kind = self.kind(r, c);
            kind >= 8 || kind == 7 || (kind == 6 && m.class == 0) || (kind == 5 && m.class != 0)
        };
        let n = ((to - from).length() / (self.cell * 0.5)).ceil().max(1.0) as i32;
        let mut previous: Option<f32> = None;
        for i in 0..=n {
            let p = from.lerp(to, i as f32 / n as f32);
            let (r, c) = self.cell_of(p);
            if self.placeable_counter(r, c) != 0 {
                return false;
            }
            let height = self.height(r, c);
            if previous.is_some_and(|h| (height - h).abs() > STEP_HEIGHT) {
                return false;
            }
            previous = Some(height);
            let around: Vec<bool> = RING.iter().map(|&(dr, dc)| blocked(r + dr, c + dc)).collect();
            let any = blocked(r, c) || around.iter().any(|&b| b);
            if wide {
                if any {
                    return false;
                }
            } else {
                if blocked(r, c) {
                    return false;
                }
                if around.iter().any(|&b| b) {
                    let mut run = 0;
                    for step in 0..12 {
                        run = if around[step % 8] { 0 } else { run + 1 };
                        if run >= 4 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Stand-in for the physics walk test (0x00685920, `CWalkHitInfo`: a swept line through the level's
    /// static shapes with the mover's radius) and for the rays GetSafeLocation's "reachable" and
    /// the fan search use (0x0067CFA0): the segment sampled every half cell with no cell of kind 7 or
    /// 8 under a sample (a shut door's or a placeable's shape, inferred). The level's walls are not read,
    /// nor the radius: kinds 9 and up are no wall here, for the Wilds' pit (kind 10 about (930, 975), a void the
    /// grid has no ground in) is open to a physics line, and the walker stops at the edge of the ground.
    /// So this is more permissive than the engine's test, which a real wall stops.
    pub fn sight(&self, from: Vec2, to: Vec2) -> bool {
        let n = ((to - from).length() / (self.cell * 0.5)).ceil().max(1.0) as i32;
        (1..=n).all(|i| {
            let (r, c) = self.cell_of(from.lerp(to, i as f32 / n as f32));
            !matches!(self.kind(r, c), 7 | 8)
        })
    }

    /// The engine's NearestFree (0x0073E7F0): the first free point within `reach` of `at` along `dir`
    /// (flattened, a unit), a step (half a cell) at a time out, at each distance a row across of
    /// -n..n cells (n = distance / cell), the first by forward distance then across; the first probe
    /// is one step along. Nothing there: GetSafeLocation (0x0073E370) with the same reach. The
    /// engine's test is IsLocationSafe (0x0073DE70), IsFree and four ray probes (0x0067CFA0) round
    /// the point, not ported: IsFree alone. The row's order and spacing are inferred (the note read
    /// the structure, not every constant).
    pub fn nearest_free(&self, at: Vec2, dir: Vec2, reach: f32, m: Mover) -> Option<Vec2> {
        let dir = dir.normalize_or_zero();
        let step = self.cell * 0.5;
        if dir != Vec2::ZERO {
            let first = at + dir * step;
            if self.is_free(first, m.size) {
                return Some(first);
            }
            let across = Vec2::new(-dir.y, dir.x);
            let mut d = step;
            while d <= reach {
                let n = (d / self.cell) as i32;
                for k in -n..=n {
                    let p = at + dir * d + across * (k as f32 * self.cell);
                    if self.is_free(p, m.size) {
                        return Some(p);
                    }
                }
                d += step;
            }
        }
        self.get_safe_location(at, 0.0, reach, m, false)
    }

    /// The engine's FanSearch (0x0073DF70), the start's first resort: for distances from a step to
    /// `reach`, an angle jittered by `rand % 90 - 45` degrees about `dir` and swept to either side by
    /// growing steps to 180, the first free point (the engine's test is IsLocationSafe; IsFree alone
    /// here). The sweep's step (15 degrees) and the order of the two sides are inferred, the
    /// termination not read, the generator not the exe's.
    pub fn fan_search(&self, start: Vec2, dir: Vec2, reach: f32, m: Mover) -> Option<Vec2> {
        let dir = dir.normalize_or(Vec2::X);
        let mut rng = Rng(u64::from(start.x.to_bits()) << 32 | u64::from(start.y.to_bits()));
        let step = self.cell * 0.5;
        let mut d = step;
        while d <= reach {
            let jitter = (rng.next() % 90) as f32 - 45.0;
            let mut sweep = 0.0f32;
            while sweep <= 180.0 {
                for side in [1.0f32, -1.0] {
                    if sweep == 0.0 && side < 0.0 {
                        continue;
                    }
                    let a = (jitter + side * sweep).to_radians();
                    let (s, c) = a.sin_cos();
                    let p = start + Vec2::new(dir.x * c - dir.y * s, dir.x * s + dir.y * c) * d;
                    if self.is_free(p, m.size) {
                        return Some(p);
                    }
                }
                sweep += 15.0;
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

    /// Where a user walks to to use a placeable: its melee-ring spot, CCPlaceable slot 38 (0x0074F240) over 0x0074DFB0
    /// (DAOLib dev/PLACEABLES.md (a)), all read.
    ///
    /// The rectangle (0x0074DFB0) is the state's patch turned by the facing as the stamp is: from its first cell's
    /// point less 0.5 m to its last cell's point plus 0.5 m on each axis (`columns - 1` and `rows - 1` cells on, via
    /// 0x00A49B70). The line from the user to its centre enters it at an edge (0x0074BBC0). A user inside it stays where
    /// it is (the engine answers -1 and 0x0074F240 returns at once, no free test). Else the spot is that edge point
    /// pushed away from the centre, along the unit vector from the centre (the user's z less the placeable's counts
    /// in it, `dz`), by the user's PersonalSpace, the template's InteractRadius and the door's extra: 0.75 of the
    /// patch's long side up to 2.5 m, or 0.25 where the door's local string 12 is set and not "none" (0x0074D250;
    /// that string is not modelled, so never 0.25 here). A user nearer the centre than the spot would be stays at the
    /// user. The two other spots are the centre moved along the facing, turned to the line's side, by InteractRadius +
    /// PersonalSpace + 0.5 + its alignment with the line (`|facing . line|`) and back the other way, no door extra.
    ///
    /// 0x0074F240 then takes the first of the line spot, the near side and the far side (only the far side with
    /// [`UseRing::retry`]) that is free ([`WalkGrid::is_free`], the
    /// engine's `MovementController::IsFree`) and, for a door, seen (`sees`, `Combat::LineOfSight` with the spot's
    /// ground height: [`crate::ground::Ground::placeable_clear`]); it asks GetSafeLocation about the spot found
    /// (to 1.5 m for a door, 3.0 else, with a ray from the spot, 0x0067CFA0), and if none of the three is accepted
    /// (or that finds nothing), GetSafeLocation about the centre, to the half diagonal of the patch (at least 1 m) plus
    /// 0.5, PersonalSpace and InteractRadius, with no ray (0x0074F5A3). None where that finds nothing too
    /// (`COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`, -5). Inferred: IsLocationSafe is IsFree here, as in
    /// [`WalkGrid::get_safe_location`], the distances are in the plane (the engine's are in space), and the
    /// radius argument of ForScript_GetSafeLocation is its largest.
    #[allow(clippy::too_many_arguments)]
    pub fn use_spot(
        &self,
        patch: &daolib_sys::WalkPatch,
        at: Vec2,
        facing: Vec2,
        user: Vec2,
        dz: f32,
        ring: UseRing,
        m: Mover,
        sees: &dyn Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        const MARGIN: f32 = 0.5;
        let length = facing.length();
        let (cos, sin) = if length > 0.0 {
            (facing.y / length, -facing.x / length)
        } else {
            (1.0, 0.0)
        };
        let to_world = |l: Vec2| Vec2::new(cos * l.x - sin * l.y + at.x, sin * l.x + cos * l.y + at.y);
        let d = user - at;
        let local_user = Vec2::new(cos * d.x + sin * d.y, -sin * d.x + cos * d.y);
        let first = Vec2::new(patch.base[0] + patch.padding, patch.base[1] + patch.padding);
        let lo = first - Vec2::splat(MARGIN);
        let hi = first
            + Vec2::new(
                patch.columns.saturating_sub(1) as f32 * patch.cell,
                patch.rows.saturating_sub(1) as f32 * patch.cell,
            )
            + Vec2::splat(MARGIN);
        let centre = (lo + hi) * 0.5;
        if local_user.cmpge(lo).all() && local_user.cmple(hi).all() {
            return Some(user);
        }
        // The slab walk of the segment from the user to the centre: where it enters the rectangle.
        let to_centre = centre - local_user;
        let mut enter = 0.0f32;
        for axis in 0..2 {
            if to_centre[axis].abs() > 1e-6 {
                let (t0, t1) = (
                    (lo[axis] - local_user[axis]) / to_centre[axis],
                    (hi[axis] - local_user[axis]) / to_centre[axis],
                );
                enter = enter.max(t0.min(t1));
            }
        }
        let edge = local_user + to_centre * enter.clamp(0.0, 1.0);
        let out = (edge - centre).extend(dz).normalize_or_zero();
        let (long, short) = {
            let (c, r) = (patch.columns as f32, patch.rows as f32);
            (c.max(r) * patch.cell, c.min(r) * patch.cell)
        };
        let extra = if ring.door { (long * 0.75).min(2.5) } else { 0.0 };
        let push = extra + ring.personal_space + ring.interact;
        let line = edge + out.truncate() * push;
        if line.distance_squared(centre) > local_user.distance_squared(centre) {
            return Some(user);
        }
        // The facing is turned to the line's side (negated where its dot with the line is negative) before the two
        // spots are made, so the first is on the side the line comes from.
        let beyond = Vec2::new(0.0, ring.interact + ring.personal_space + out.y.abs() + MARGIN);
        let beyond = if out.y < 0.0 { -beyond } else { beyond };
        let spots = [to_world(line), to_world(centre + beyond), to_world(centre - beyond)];
        let accepted = spots
            .iter()
            .copied()
            .skip(if ring.retry { 2 } else { 0 })
            .find(|p| self.is_free(*p, m.size) && (!ring.door || sees(*p)));
        let centre = to_world(centre);
        accepted
            .and_then(|p| self.get_safe_location(p, 0.0, if ring.door { 1.5 } else { 3.0 }, m, true))
            .or_else(|| {
                let half_diagonal = (long * long * 0.25 + short * short * 0.25).sqrt();
                let reach = half_diagonal.max(1.0) + MARGIN + ring.personal_space + ring.interact;
                self.get_safe_location(centre, 0.0, reach, m, false)
            })
    }

    /// The engine's GetSafeLocation (0x0073E370): `at` itself if it is safe (only with a `min_radius`
    /// of 0), then square rings about it from `min_radius` (a step, half a cell, if 0) to
    /// `max_radius`, a step more each, each point tested in [`WalkGrid::ring`]'s order; the first safe
    /// one wins. `reachable` asks a line from `at` to the candidate too (the engine's physics ray,
    /// 0x0067CFA0 with mask 0x2011124: [`WalkGrid::sight`] here). Safe is IsLocationSafe
    /// (0x0073DE70): [`WalkGrid::is_free`] here, without its four rays and the creature check
    /// (0x0073D780, passed by the party's arrival and SetPosition). None where nothing is found; the
    /// engine leaves the output alone and the callers keep their spot.
    pub fn get_safe_location(
        &self,
        at: Vec2,
        min_radius: f32,
        max_radius: f32,
        m: Mover,
        reachable: bool,
    ) -> Option<Vec2> {
        if min_radius == 0.0 && self.is_free(at, m.size) {
            return Some(at);
        }
        let step = self.cell * 0.5;
        if step <= 0.0 {
            return None;
        }
        let mut r = if min_radius > 0.0 { min_radius } else { step };
        while r <= max_radius {
            for p in Self::ring(at, r, step) {
                if self.is_free(p, m.size) && (!reachable || self.sight(at, p)) {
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
    /// the engine visits them (0x00A46CC0, DAOLib's navigation::Footprint): column by column, each
    /// cell's point turned from +y to the facing (x and y alone) and moved to the place.
    fn footprint(&self, patch: &daolib_sys::WalkPatch, at: Vec2, facing: Vec2) -> Vec<(i32, i32, u8)> {
        let length = facing.length();
        let (cos, sin) = if length > 0.0 {
            (facing.y / length, -facing.x / length)
        } else {
            (1.0, 0.0)
        };
        let mut out = Vec::new();
        for column in 0..patch.columns {
            for row in 0..patch.rows {
                let px = patch.base[0] + column as f32 * patch.cell + patch.padding;
                let py = patch.base[1] + row as f32 * patch.cell + patch.padding;
                let x = cos * px - sin * py + at.x;
                let y = sin * px + cos * py + at.y;
                let kind = patch
                    .cells
                    .get((row * patch.columns + column) as usize)
                    .map_or(1, |b| b & 0x0F);
                let (r, c) = self.cell_of(Vec2::new(x, y));
                out.push((r, c, kind));
            }
        }
        out
    }

    /// A placeable's patch stamped in as it enters a state: the patch's kind where the level's is
    /// under 8 (a closed door 7, blocked 8).
    pub fn stamp(&mut self, owner: u32, patch: &daolib_sys::WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, kind) in self.footprint(patch, at, facing) {
            if self.kind(row, column) < 8 {
                self.set_kind(row, column, kind);
                if kind >= 7 {
                    self.stampers.insert((row, column), owner);
                }
            }
        }
    }

    /// The placeable whose patch stamped a cell (its door's, a chest's), none for a cell of the level's own.
    pub fn stamper(&self, row: i32, column: i32) -> Option<u32> {
        self.stampers.get(&(row, column)).copied()
    }

    /// A placeable's patch taken out as it leaves a state: a 7 or an 8 under any of its cells is 1.
    pub fn unstamp(&mut self, owner: u32, patch: &daolib_sys::WalkPatch, at: Vec2, facing: Vec2) {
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

    /// Whether a straight walk between two cells crosses only open ground, for pulling a found path
    /// taut (Paragon's own: the engine's path smoothing is not read): every cell the segment touches
    /// under kind 5, so a cell the search stepped over at a cost stays a waypoint.
    fn clear(&self, a: (i32, i32), b: (i32, i32)) -> bool {
        let (from, to) = (self.centre(a.0, a.1).truncate(), self.centre(b.0, b.1).truncate());
        let steps = ((to - from).length() / (self.cell * 0.25)).ceil().max(1.0) as i32;
        (0..=steps).all(|i| {
            let p = from.lerp(to, i as f32 / steps as f32);
            let (r, c) = self.cell_of(p);
            self.walkable(r, c)
        })
    }

    /// The fine search's step rule (0x00A455C0): from a cell under 9 onto one under 8, the height
    /// step 0.5 m or less; a wide mover will not step onto a crowded cell (0x00A461A0); a diagonal
    /// is dropped when either orthogonal cell is kind 7.
    fn step_ok(&self, from: (i32, i32), to: (i32, i32), m: Mover) -> bool {
        let (dr, dc) = (to.0 - from.0, to.1 - from.1);
        self.kind(from.0, from.1) < 9
            && self.kind(to.0, to.1) < 8
            && (self.height(to.0, to.1) - self.height(from.0, from.1)).abs() <= STEP_HEIGHT
            && !(m.size > self.cell && self.crowd_counter(to.0, to.1) != 0)
            && !(dr != 0 && dc != 0 && (self.kind(from.0 + dr, from.1) == 7 || self.kind(from.0, from.1 + dc) == 7))
    }

    /// The fine search's cost of a step onto a cell (0x00A45AA0): an orthogonal step 1, a diagonal 1.5
    /// (the note's "dx + 1.5 dy" form read so: inferred), then +7 for a stamp of the mover's own
    /// class, +3 for a crowded cell, +8 for kind 7, +1 for each of the four diagonal neighbours of kind
    /// 8 and up and +1 more if any neighbour is kind 7 (the note's "diagonal-ish": inferred as the
    /// eight), +2 for a placeable counter.
    fn step_cost(&self, to: (i32, i32), diagonal: bool, m: Mover) -> f32 {
        let (r, c) = to;
        let mut cost = if diagonal { 1.5 } else { 1.0 };
        let kind = self.kind(r, c);
        if kind == m.own_stamp() {
            cost += 7.0;
        }
        if self.crowd_counter(r, c) != 0 {
            cost += 3.0;
        }
        if kind == 7 {
            cost += 8.0;
        }
        for (dr, dc) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            if self.kind(r + dr, c + dc) >= 8 {
                cost += 1.0;
            }
        }
        if (-1..=1).any(|dr| (-1..=1).any(|dc| (dr, dc) != (0, 0) && self.kind(r + dr, c + dc) == 7)) {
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
        self.fine_search(start, goal, m)
            .filter(|(_, complete)| *complete)
            .map(|(cells, _)| cells)
    }

    /// [`WalkGrid::search`], and where the goal cannot be reached the cells to the nearest one that can: the fine search
    /// (0x00A555B0) ends a failed search by building its path from the best node it kept (read: the path is built from
    /// a node kept at the end, and 0x00A4D1F0 walks it, counting the failure, instead of answering 5). That node is the
    /// pushed node of the smallest heuristic, the first found among equals (lib-agent-2): the search starts with the
    /// start kept (0x00A555F1, its heuristic from the cost object's slot +8, 0x00A555FD); each node the neighbour-add
    /// pushes (0x00A552E0, sibling 0x00A55480) has the same heuristic taken (0x00A5531C) and replaces the kept node only
    /// when strictly smaller (0x00A55452-0x00A55465); on failure 0x00A54EF0 builds the path to it. INFERRED: slot +8 is
    /// the octile distance in cells used here, and the push order (which decides ties) is this neighbour order. The flag
    /// is whether the goal itself was reached. None for a start that is the best.
    fn fine_search(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<(Vec<(i32, i32)>, bool)> {
        self.index(start.0, start.1)?;
        self.index(goal.0, goal.1)?;
        if start == goal {
            return Some((vec![start], true));
        }
        let count = (self.columns * self.rows) as usize;
        let mut cost = vec![f32::INFINITY; count];
        let mut came: Vec<u32> = vec![u32::MAX; count];
        let mut open = BinaryHeap::new();
        let at = |r: i32, c: i32| (r * self.columns + c) as usize;
        // Octile distance at the cheapest step costs (1 and 1.5): never over the true cost.
        let guess = |r: i32, c: i32| {
            let (dr, dc) = ((r - goal.0).abs() as f32, (c - goal.1).abs() as f32);
            dr.max(dc) + 0.5 * dr.min(dc)
        };
        cost[at(start.0, start.1)] = 0.0;
        open.push(Open {
            f: guess(start.0, start.1),
            cell: start,
        });
        let mut best = (guess(start.0, start.1), start);
        while let Some(Open { cell: (r, c), .. }) = open.pop() {
            if (r, c) == goal {
                break;
            }
            let here = cost[at(r, c)];
            // The neighbour-add's push order, which breaks ties for the kept node (lib-agent-2,
            // %TEMP%\lib-agent-2-astarkeep.md): (x+1, y), (x-1, y), (x, y+1), (x, y-1), then the diagonals. A cell here is
            // (row, column) with the row along y. INFERRED: which half of the engine's node word is x, and the diagonals'
            // own order (kept as before).
            for (dr, dc) in [(0, 1), (0, -1), (1, 0), (-1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
                let (nr, nc) = (r + dr, c + dc);
                if !self.step_ok((r, c), (nr, nc), m) {
                    continue;
                }
                let next = here + self.step_cost((nr, nc), dr != 0 && dc != 0, m);
                if next < cost[at(nr, nc)] {
                    cost[at(nr, nc)] = next;
                    came[at(nr, nc)] = at(r, c) as u32;
                    open.push(Open {
                        f: next + guess(nr, nc),
                        cell: (nr, nc),
                    });
                    // The kept node, replaced on a push only by a strictly smaller heuristic (0x00A55452-0x00A55465).
                    if guess(nr, nc) < best.0 {
                        best = (guess(nr, nc), (nr, nc));
                    }
                }
            }
        }
        let complete = came[at(goal.0, goal.1)] != u32::MAX;
        let end = if complete { goal } else { best.1 };
        let mut cells = vec![end];
        let mut i = at(end.0, end.1);
        while came[i] != u32::MAX {
            i = came[i] as usize;
            cells.push(((i as i32) / self.columns, (i as i32) % self.columns));
        }
        cells.reverse();
        Some((cells, complete))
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
    /// that one with no look at the cell, and in a block of several the region is the first entrance a flood from the
    /// cell reaches inside the block (0x00A4B190): over the cells the coarse level passes (kinds under 9, a height step
    /// of 0.5 m or less), a queue taking the neighbours below, above, left and right in that order, each popped cell
    /// compared with the block's entrances in their order; an entrance counts when it has two edges or more, or one
    /// whose far end has two or more. A cell the flood cannot take (kind 9 or more) or one cut off from every
    /// counted entrance has none.
    pub(crate) fn region_of(&self, row: i32, column: i32) -> Option<usize> {
        let (block, level) = self.block_of(row, column)?;
        let entrances = level.blocks.get(block as usize)?;
        match entrances.len() {
            0 => return None,
            1 => return Some(0),
            _ => {}
        }
        if self.kind(row, column) >= 9 {
            return None;
        }
        let size = level.block_cells;
        let (top, left) = (
            (block as i32 / level.columns) * size,
            (block as i32 % level.columns) * size,
        );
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
        seen[local(row, column)] = true;
        queue.push_back((row, column));
        while let Some((r, c)) = queue.pop_front() {
            if let Some(k) =
                (0..entrances.len()).find(|&k| (entrances[k].row, entrances[k].column) == (r, c) && counted(k))
            {
                return Some(k);
            }
            for (nr, nc) in [(r + 1, c), (r - 1, c), (r, c - 1), (r, c + 1)] {
                let inside = nr >= top && nr < top + size && nc >= left && nc < left + size;
                if inside
                    && !seen[local(nr, nc)]
                    && self.kind(r, c) < 9
                    && self.kind(nr, nc) < 9
                    && (self.height(nr, nc) - self.height(r, c)).abs() <= STEP_HEIGHT
                {
                    seen[local(nr, nc)] = true;
                    queue.push_back((nr, nc));
                }
            }
        }
        None
    }

    /// An entrance's parent super node (DAOLib #215, FUN_00A49D10 and FUN_00A49F00): the second level's block over the
    /// block, and the parent byte. None on a grid of one level.
    fn super_node(&self, node: (u32, u8)) -> Option<(u32, u8)> {
        let (first, second) = (self.levels.first()?, self.levels.get(1)?);
        let parent = first.blocks.get(node.0 as usize)?.get(node.1 as usize)?.parent;
        let (column, row) = (node.0 as i32 % first.columns, node.0 as i32 / first.columns);
        // (col >> 1) + ((columns + 1) / 2) * (row >> 1) (0x00A49D34-0x00A49D63): the second level's columns.
        let block = (column >> 1) + second.columns * (row >> 1);
        (parent >= 0).then_some((block as u32, parent as u8))
    }

    /// The octile distance in cells the coarse levels share, a diagonal costing `diagonal`.
    fn octile(a: (i32, i32), b: (i32, i32), diagonal: f32) -> f32 {
        let (dr, dc) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        dr.min(dc) as f32 * diagonal + (dr.max(dc) - dr.min(dc)) as f32
    }

    /// What a coarse step onto a node (not the goal, at a distance) adds to its octile cost (MapAbstractionSearchEnvironment's
    /// slot 2, 0x00A457E0; the second level's 0x00A45670 the same): twice the block side for a placeable counter on its
    /// cell, and again for a cell of kind over 7, of kind 6, or crowded.
    fn coarse_penalty(&self, at: (i32, i32), side: f32) -> f32 {
        let mut cost = 0.0;
        if self.placeable_counter(at.0, at.1) != 0 {
            cost += side;
        }
        let kind = self.kind(at.0, at.1);
        if kind > 7 || kind == 6 || self.crowd_counter(at.0, at.1) != 0 {
            cost += side;
        }
        cost
    }

    /// The second level's route between two super nodes (0x00A4D8E0 over MapSuperAbstractionSearchEnvironment, vtable
    /// 0xB592CC, with the first level's A* 0x00A53440): a step costs the octile distance in cells (the diagonal the
    /// square root of two, the double 0xB55040, not the fine level's 1.5) between the nodes' places with
    /// [`Self::coarse_penalty`] (the side twice the first level's block, 0x00A49F70), and the A* weighs the estimate,
    /// the same distance to the goal: f = g + 1.2 h (0x00A53394, the double 0xAFEBC0). A second-level entrance's place
    /// is its own cell; INFERRED: the start's and goal's nodes take the start's and goal's cells, as the first level's
    /// do (0x00A4A8E0 joins the cells to the second level and was not read).
    fn super_route(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
    ) -> Option<Vec<(u32, u8)>> {
        let second = self.levels.get(1)?;
        let place = |n: (u32, u8)| {
            if n == from {
                start
            } else if n == to {
                goal
            } else {
                let e = &second.blocks[n.0 as usize][n.1 as usize];
                (e.row, e.column)
            }
        };
        let side = second.block_cells as f32;
        coarse_astar(
            from,
            to,
            |n| second.blocks[n.0 as usize][n.1 as usize].edges.clone(),
            |a, b| {
                let cost = Self::octile(place(a), place(b), std::f32::consts::SQRT_2);
                if b != to && cost != 0.0 {
                    cost + self.coarse_penalty(place(b), side)
                } else {
                    cost
                }
            },
            |n| Self::octile(place(n), goal, std::f32::consts::SQRT_2),
            SUPER_WEIGHT,
        )
    }

    /// The first level's entrance under a super node (0x00A4A080): in the child blocks of its block, top left, bottom
    /// left, top right, bottom right in that order (the left two only where the columns are odd and the block is in
    /// the last column), the first entrance whose parent is the node's entrance.
    fn entrance_under(&self, node: (u32, u8)) -> Option<(u32, u8)> {
        let (first, second) = (self.levels.first()?, self.levels.get(1)?);
        let (column, row) = (
            2 * (node.0 as i32 % second.columns),
            2 * (node.0 as i32 / second.columns),
        );
        let right = column + 1 < first.columns;
        [(0, 0), (0, 1), (1, 0), (1, 1)]
            .into_iter()
            .filter(|&(dc, _)| dc == 0 || right)
            .filter(|&(_, dr)| row + dr < first.rows)
            .find_map(|(dc, dr)| {
                let block = ((column + dc) + (row + dr) * first.columns) as u32;
                let k = first
                    .blocks
                    .get(block as usize)?
                    .iter()
                    .position(|e| e.parent == node.1 as i32)?;
                Some((block, k as u8))
            })
    }

    /// The coarse route between two cells (0x00A4D8E0, the first level's search, 0x00A53440): an A* over the first
    /// level's entrances, a node a block and its region, its edges the file's; a cell for each node, the start's and
    /// goal's own cells for the first and the last (the engine overwrites the two regions' places with them for the
    /// search). A step costs the octile distance between the two nodes' cells (a diagonal the square root of two, the
    /// estimate the same) and, onto a node that is not the goal (MapAbstractionSearchEnvironment's cost, slot 2
    /// 0x00A457E0): 1 more if its block has regions other than one, and [`Self::coarse_penalty`].
    ///
    /// On a grid of two levels where the two ends' parents differ, the second level is searched first
    /// ([`Self::super_route`], section 10 of DAOLib's dev/PATHFINDING.md): no route there is no route (5, INFERRED: the
    /// setup's failure return was not read); a route of more than 5 nodes confines the first level to the entrances
    /// whose parents it passes (the mask, 0x00A464D0; the first level's successor, 0x00A45F20, drops any other); and a
    /// route of 26 nodes or more plans only to its middle node's entrance (route[n / 2], 0x00A4A080), the route
    /// returned as [`Coarse::Midway`]. Not read: how the start and goal join the second level (0x00A4A8E0), and what
    /// follows the midpoint plan (0x00A4DC9C); and the cost's neighbour test, behind a flag of the environment's that no
    /// mover has set in play so far.
    pub(crate) fn coarse_route(&self, start: (i32, i32), goal: (i32, i32)) -> Coarse {
        let (Some((sb, level)), Some((gb, _))) = (self.block_of(start.0, start.1), self.block_of(goal.0, goal.1))
        else {
            return Coarse::Nowhere;
        };
        let (Some(sr), Some(gr)) = (self.region_of(start.0, start.1), self.region_of(goal.0, goal.1)) else {
            return Coarse::Nowhere;
        };
        if (sb, sr) == (gb, gr) {
            return Coarse::Same;
        }
        let from = (sb, sr as u8);
        let mut to = (gb, gr as u8);
        // The second level, where there is one and the ends' parents differ.
        let mut mask: Option<HashSet<(u32, u8)>> = None;
        let mut midway = false;
        if let (Some(a), Some(b)) = (self.super_node(from), self.super_node(to))
            && a != b
        {
            let Some(route) = self.super_route(a, b, start, goal) else {
                return Coarse::Nowhere;
            };
            if route.len() > SUPER_MASK_OVER {
                mask = Some(route.iter().copied().collect());
            }
            if route.len() >= SUPER_MIDPOINT_AT {
                let Some(middle) = self.entrance_under(route[route.len() / 2]) else {
                    return Coarse::Nowhere;
                };
                to = middle;
                midway = true;
            }
        }
        let place = |n: (u32, u8)| -> (i32, i32) {
            if n == from {
                start
            } else if n == to && !midway {
                goal
            } else {
                let e = &level.blocks[n.0 as usize][n.1 as usize];
                (e.row, e.column)
            }
        };
        let target = place(to);
        let side = 2.0 * level.block_cells as f32;
        let route = coarse_astar(
            from,
            to,
            |n| {
                level.blocks[n.0 as usize][n.1 as usize]
                    .edges
                    .iter()
                    .copied()
                    // 0x00A45F20: a neighbour only if mask[its parent block] has the bit of its parent entrance.
                    .filter(|&next| {
                        mask.as_ref()
                            .is_none_or(|m| self.super_node(next).is_some_and(|p| m.contains(&p)))
                    })
                    .collect()
            },
            |a, b| {
                let mut cost = Self::octile(place(a), place(b), std::f32::consts::SQRT_2);
                if b != to && cost != 0.0 {
                    if level.blocks[b.0 as usize].len() != 1 {
                        cost += 1.0;
                    }
                    cost += self.coarse_penalty(place(b), side);
                }
                cost
            },
            |n| Self::octile(place(n), target, std::f32::consts::SQRT_2),
            1.0,
        );
        match route {
            Some(nodes) => {
                let cells = nodes.into_iter().map(place).collect();
                if midway {
                    Coarse::Midway(cells)
                } else {
                    Coarse::Route(cells)
                }
            }
            None => Coarse::Nowhere,
        }
    }

    /// RequestPath's search (0x00A4E1B0 and 0x00A4D1F0) between two cells: the coarse route, then a fine stretch
    /// between each two of its points, as the engine plans them. A walker's search plans a stretch as it nears the
    /// end of the last; this runs the whole to its end, as DAOLib's does to have the whole path.
    ///
    /// - Between cells of one region of a block (or on a grid with no coarse level) the walk is one fine search.
    /// - A stretch runs from where the last ended to the next coarse node's cell, skipping a node on a cell of kind 8
    ///   or more (0x00A4D1F0 steps the index on while the cell is over 7), and the last runs to the goal itself.
    /// - A stretch that cannot reach its end ends at the node the fine search kept ([`WalkGrid::fine_search`]) and the
    ///   next stretch starts from there; two stretches in a row falling short end the whole search there, as found
    ///   (the answer 1, "gave up part way": the count at the path's +0x48, its flag at +1). A last stretch that
    ///   falls short ends it too. A stretch that gets to its end resets the count.
    /// - A stretch whose path holds a cell of kind 7 is the answer 6, the barred cell the one nearest its end (see the
    ///   comment in the loop: 0x00A54EF0 keeps only that cell as the path and 0x00A4D1F0 answers 6 for it).
    ///
    /// Not matched: the engine commits only the first half, or a quarter, of a stretch's tail in the last block
    /// reached (when the next stretch's start is not seen from it, 0x00A4C140, 0x00A4BAA0) and starts the next from
    /// there, which smooths the path; a stretch here is committed whole. The fine search's time slice is not
    /// modelled: a stretch runs to its end.
    ///
    /// A route over the second level of 26 nodes or more is planned to its middle only ([`Coarse::Midway`]); the
    /// walker, arrived there, asks again, and so does this, from where the round ended, until a round plans to the goal
    /// (INFERRED: what follows the midpoint plan, 0x00A4DC9C, was not read; the running game's walks to the far end of
    /// the large areas are found whole, which a walker that asks again gives).
    pub fn search_route(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<Found> {
        let (mut found, mut midway) = self.search_round(start, goal, m)?;
        // A round planned to a middle that reached it goes on from there. A round that goes nowhere ends the search; the
        // count bounds a loop on a grid of a fault.
        for _ in 0..64 {
            if !midway || !found.complete || found.barred.is_some() {
                break;
            }
            let at = *found.cells.last()?;
            let (next, again) = self.search_round(at, goal, m)?;
            midway = again;
            found.cells.extend_from_slice(&next.cells[1..]);
            found.complete = next.complete && next.cells.len() > 1;
            found.barred = next.barred;
        }
        found.complete &= !midway;
        Some(found)
    }

    /// One round of the search (see [`WalkGrid::search_route`]): its cells, and whether it was planned to the middle of a
    /// long route only.
    fn search_round(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<(Found, bool)> {
        self.index(start.0, start.1)?;
        self.index(goal.0, goal.1)?;
        let (nodes, midway) = match self.coarse_route(start, goal) {
            Coarse::Nowhere if !self.levels.is_empty() => return None,
            Coarse::Route(cells) => (cells, false),
            Coarse::Midway(cells) => (cells, true),
            _ => (vec![start, goal], false),
        };
        let last = nodes.len() - 1;
        let mut cells = vec![start];
        let (mut at, mut index, mut short) = (start, 0, 0);
        let complete = loop {
            index += 1;
            let target = loop {
                if index >= last {
                    index = last;
                    // A long route's plan ends at its middle node's entrance (Coarse::Midway), not at the goal.
                    break if midway { nodes[last] } else { goal };
                }
                if self.kind(nodes[index].0, nodes[index].1) > 7 {
                    index += 1;
                    continue;
                }
                break nodes[index];
            };
            let (path, reached) = self.fine_search(at, target, m)?;
            let end = *path.last()?;
            // The fine search ends by building its path (0x00A54EF0) from the goal or the kept node back to the start, and
            // then looks along it from that end for a cell the environment calls the barred kind (MapSearchEnvironment's
            // slot 3, 0x00A45570: kind 7): the first it finds replaces the whole path (the path is that one cell), which
            // 0x00A4D1F0 then sees is kind 7 and answers 6 with. So a shut door's cell anywhere on a stretch's path,
            // the start's included, bars the walk, the cell the one nearest the stretch's end.
            if let Some(&barred) = path.iter().rev().find(|&&(r, c)| self.kind(r, c) == 7) {
                let barred = Some(barred);
                return Some((
                    Found {
                        cells,
                        complete: false,
                        barred,
                    },
                    false,
                ));
            }
            cells.extend_from_slice(&path[1..]);
            at = end;
            if !reached && index != last {
                short += 1;
                if short > 1 {
                    break false;
                }
            } else {
                short = 0;
                if index == last {
                    break reached;
                }
            }
        };
        Some((
            Found {
                cells,
                complete,
                barred: None,
            },
            midway,
        ))
    }

    /// A path from one point of the level to another, each point on the ground; None where nothing
    /// joins them. RequestPath's order (0x0073EA80), for a mover of the default size: see
    /// [`WalkGrid::find_route`].
    pub fn find_path(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec3>> {
        // A path barred by a door (answer 6) is no path here: the click's walk goes nowhere.
        self.find_route(from, to, Mover::default())
            .filter(|r| r.barred.is_none())
            .map(|r| r.points)
    }

    /// RequestPath's order (CCObject::RequestPath 0x0073EA80) for a mover over this grid:
    ///
    /// 1. a goal that is not free ([`WalkGrid::is_free`]) takes NearestFree within [`GOAL_REACH`]
    ///    back toward the start; none found, it stays as it is;
    /// 2. a start that is not free takes the fan search within [`START_REACH`] toward the goal (the
    ///    path's start changes, the creature is not moved), else NearestFree within the same (the
    ///    creature is moved there, `Route::moved_start`); neither, it stays and the search runs
    ///    from the blocked cell;
    /// 3. the mover's own stamp and its walk-to target's are lifted (LiftObstacle 0x00A627D0) and put
    ///    back after: no creature is stamped here, so nothing is lifted;
    /// 4. a straight walk ([`WalkGrid::direct`]) is tried, a two-point path if it passes; else the
    ///    fine search; and if that finds nothing and the ends are within 0.5 m of a height, the physics
    ///    straight line (0x00685920) with the mover's radius, here [`WalkGrid::sight`]: a path if
    ///    clear (answer 1), else none (answer 5). A fine path over a kind 7 cell is answer 6 ([`Route::barred`]);
    ///    the engine's other answers (7 and the rest) are not made here.
    ///
    /// A path of one point is the start already at the goal.
    pub fn find_route(&self, from: Vec2, to: Vec2, m: Mover) -> Option<Route> {
        let (mut start, mut goal) = (from, to);
        let dir = (goal - start).normalize_or_zero();
        if !self.is_free(goal, m.size) {
            // The result of NearestFree is ignored by RequestPath when it finds nothing.
            if let Some(g) = self.nearest_free(goal, -dir, GOAL_REACH, m) {
                goal = g;
            }
        }
        let mut moved_start = None;
        if !self.is_free(start, m.size) {
            if let Some(s) = self.fan_search(start, dir, START_REACH, m) {
                start = s;
            } else if let Some(s) = self.nearest_free(start, dir, START_REACH, m) {
                start = s;
                moved_start = Some(s);
            }
        }
        let on_ground = |p: Vec2| p.extend(self.ground(p));
        let (a, b) = (self.cell_of(start), self.cell_of(goal));
        // Already there: a path of one point.
        if start.distance(goal) < 0.01 {
            return Some(Route {
                points: vec![on_ground(start)],
                moved_start,
                barred: None,
            });
        }
        if self.direct(start, goal, m) {
            return Some(Route {
                points: vec![on_ground(start), on_ground(goal)],
                moved_start,
                barred: None,
            });
        }
        let found = self.search_route(a, b, m);
        // Answer 6: a stretch of the search ended on a shut door's cell (kind 7); no path is made.
        if let Some(Found {
            barred: Some((r, c)), ..
        }) = &found
        {
            let at = self.centre(*r, *c);
            return Some(Route {
                points: Vec::new(),
                moved_start,
                barred: Some(Vec2::new(at.x, at.y)),
            });
        }
        let Some(Found { cells, complete, .. }) = found.filter(|f| f.complete || f.cells.len() > 1) else {
            // The last fallback: a straight line the physics walk test passes, the ends within 0.5 m
            // of a height (0x00B1B7B4).
            let straight = (self.ground(start) - self.ground(goal)).abs() < 0.5 && self.sight(start, goal);
            return straight.then(|| Route {
                points: vec![on_ground(start), on_ground(goal)],
                moved_start,
                barred: None,
            });
        };
        if cells.len() == 1 {
            // Both ends in one cell, a straight walk the cell's kind refused (a shut door's): two points.
            return Some(Route {
                points: vec![on_ground(start), on_ground(goal)],
                moved_start,
                barred: None,
            });
        }
        // A goal the search could not reach: the path ends at the nearest cell it could (see [`WalkGrid::search_route`]),
        // and the goal's own point is not the path's end.
        let goal = if complete {
            goal
        } else {
            self.centre(cells[cells.len() - 1].0, cells[cells.len() - 1].1)
                .truncate()
        };
        // The cells pulled taut: from each kept cell, the farthest along that a straight walk reaches.
        let mut kept = vec![cells[0]];
        let mut k = 0;
        while k + 1 < cells.len() {
            let mut far = k + 1;
            for j in (k + 1..cells.len()).rev() {
                if self.clear(cells[k], cells[j]) {
                    far = j;
                    break;
                }
            }
            kept.push(cells[far]);
            k = far;
        }
        let mut points: Vec<Vec3> = kept.iter().map(|&(r, c)| self.centre(r, c)).collect();
        // The ends where they are, not their cells' middles.
        let last = points.len() - 1;
        (points[0].x, points[0].y) = (start.x, start.y);
        (points[last].x, points[last].y) = (goal.x, goal.y);
        Some(Route {
            points,
            moved_start,
            barred: None,
        })
    }
}

/// What the coarse level says of a walk (0x00A4D8E0): no region for an end (the answer 8) or no route (5), both ends in
/// one region of one block (7, the fine search alone), or the route's cells.
#[derive(Debug)]
pub(crate) enum Coarse {
    Nowhere,
    Same,
    Route(Vec<(i32, i32)>),
    /// A long second-level route planned to its middle only: the cells to the entrance under that node.
    Midway(Vec<(i32, i32)>),
}

/// The first coarse level's A* (0x00A53440, shared by the second level's environment): from a node to the goal over
/// `edges`, a step costing `step`, the estimate weighed by `weight` (1 on the first level, 1.2 on the second). The
/// route's nodes, the start first; the popped goal ends it. Ties go to the earliest pushed (the engine's heap order,
/// 0x00A536A0, is not read).
fn coarse_astar(
    from: (u32, u8),
    to: (u32, u8),
    edges: impl Fn((u32, u8)) -> Vec<(u32, u8)>,
    step: impl Fn((u32, u8), (u32, u8)) -> f32,
    guess: impl Fn((u32, u8)) -> f32,
    weight: f32,
) -> Option<Vec<(u32, u8)>> {
    let mut best: HashMap<(u32, u8), (f32, Option<(u32, u8)>)> = HashMap::new();
    let mut open = BinaryHeap::new();
    let mut seq = 0u32;
    best.insert(from, (0.0, None));
    open.push(CoarseOpen {
        f: weight * guess(from),
        seq,
        node: from,
    });
    while let Some(CoarseOpen { node, f, .. }) = open.pop() {
        let g = best[&node].0;
        if f > g + weight * guess(node) + 1e-3 {
            continue;
        }
        if node == to {
            let mut nodes = vec![node];
            let mut at = node;
            while let Some(prev) = best[&at].1 {
                nodes.push(prev);
                at = prev;
            }
            nodes.reverse();
            return Some(nodes);
        }
        for next in edges(node) {
            let cost = g + step(node, next);
            if best.get(&next).is_none_or(|b| cost < b.0) {
                best.insert(next, (cost, Some(node)));
                seq += 1;
                open.push(CoarseOpen {
                    f: cost + weight * guess(next),
                    seq,
                    node: next,
                });
            }
        }
    }
    None
}

/// A search's outcome ([`WalkGrid::search_route`]).
#[derive(Debug)]
pub struct Found {
    /// The cells walked, the start first; the last is the goal's where `complete`, else where the search gave up.
    pub cells: Vec<(i32, i32)>,
    /// Whether the goal was reached.
    pub complete: bool,
    /// The answer 6: the kind 7 cell (a shut door's) nearest the end of a stretch's path, no path then.
    pub barred: Option<(i32, i32)>,
}

struct CoarseOpen {
    f: f32,
    seq: u32,
    node: (u32, u8),
}

impl PartialEq for CoarseOpen {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for CoarseOpen {}

impl Ord for CoarseOpen {
    fn cmp(&self, other: &Self) -> Ordering {
        // The lowest f first, the earliest pushed among equals (the engine's tie order is not read).
        other.f.total_cmp(&self.f).then(other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for CoarseOpen {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(PartialEq)]
struct Open {
    f: f32,
    cell: (i32, i32),
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.total_cmp(&self.f) // the lowest first
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(bytes: Vec<u8>, side: i32) -> WalkGrid {
        let count = (side * side) as usize;
        WalkGrid {
            columns: side,
            rows: side,
            cell: 0.5,
            base: Vec2::ZERO,
            bytes,
            sounds: Vec::new(),
            heights: vec![0; count],
            height_unit: 0.0,
            levels: Vec::new(),
            stampers: HashMap::new(),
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

    #[test]
    fn is_free_blocks_by_kind_and_by_distance_to_the_cells_middle() {
        let g = grid();
        let blocked = g.centre(2, 2).truncate();
        assert!(!g.is_free(blocked, 0.5));
        // Less than a cell from the blocked cell's middle: still blocked; a cell or more: free.
        assert!(!g.is_free(blocked + Vec2::new(0.0, 0.4), 0.5));
        assert!(g.is_free(blocked + Vec2::new(0.0, 0.55), 0.5));
        // A big mover is blocked from farther: radius 1 m.
        assert!(!g.is_free(blocked + Vec2::new(0.0, 0.8), 2.0));
        // Kinds 5 and 6 (stamps) never block IsFree; 6 does with the stamps flag; 8 and 9 block.
        let mut g = make(vec![0u8; 100], 10);
        let p = g.centre(5, 5).truncate();
        for (kind, plain, counted) in [
            (5, true, true),
            (6, true, false),
            (7, false, false),
            (8, false, false),
            (9, false, false),
        ] {
            g.set_kind(5, 5, kind);
            assert_eq!(g.is_free(p, 0.5), plain, "kind {kind}");
            assert_eq!(g.is_free_with(p, 0.25, true, false), counted, "kind {kind} counted");
        }
        // Counters do not block unless asked: crowding bits 6 and 7.
        g.set_kind(5, 5, 1);
        g.bytes[5 * 10 + 5] |= 0x40;
        assert!(g.is_free(p, 0.5));
        assert!(!g.is_free_with(p, 0.25, false, true));
        // Off the grid far away: free; the base's corner within a cell of a point off the top: not.
        assert!(g.is_free(Vec2::new(-5.0, -5.0), 0.5));
        assert!(g.is_free(Vec2::new(50.0, 50.0), 0.5));
    }

    #[test]
    fn a_blocked_goal_takes_the_nearest_free_ground_back_toward_the_start() {
        let g = grid();
        let m = Mover::default();
        let blocked = g.centre(2, 2).truncate();
        let start = g.centre(8, 2).truncate();
        let route = g
            .find_route(start, blocked, m)
            .expect("a route to the blocked goal's neighbour");
        let end = route.points.last().unwrap().truncate();
        assert!(g.is_free(end, m.size));
        assert!(end.distance(blocked) <= GOAL_REACH);
        assert!(end.y > blocked.y, "back toward the start (larger y)");
        assert!(route.moved_start.is_none());
        // Nothing free within 2 m: the goal is kept as it is (and, a kind 8 cell, nothing reaches it: the walk goes to
        // the nearest cell that can be reached, the corner of the open patch toward it).
        let mut walled = make(vec![8u8; 400], 20);
        for r in 0..3 {
            for c in 0..3 {
                walled.set_kind(r, c, 1);
            }
        }
        let goal = walled.centre(15, 15).truncate();
        assert_eq!(walled.nearest_free(goal, Vec2::X, GOAL_REACH, m), None);
        let route = walled
            .find_route(walled.centre(1, 1).truncate(), goal, m)
            .expect("as near as it goes");
        assert_eq!(walled.cell_of(route.points.last().unwrap().truncate()), (2, 2));
    }

    #[test]
    fn a_blocked_start_is_moved_only_by_a_nearest_free_hit() {
        let g = grid();
        let m = Mover::default();
        let open = g.centre(8, 1).truncate();
        let blocked = g.centre(2, 2).truncate();
        // A fan search's hit changes the path's start and does not move the creature.
        let route = g.find_route(blocked, open, m).expect("a route from the blocked cell");
        assert!(g.fan_search(blocked, open - blocked, START_REACH, m).is_some());
        assert!(route.moved_start.is_none());
        assert!(g.is_free(route.points[0].truncate(), m.size));
        // NearestFree itself finds free ground toward the goal, which a caller moves a creature to.
        let near = g
            .nearest_free(blocked, open - blocked, START_REACH, m)
            .expect("ground within 5 m");
        assert!(g.is_free(near, m.size) && near.distance(blocked) <= START_REACH);
        // A free start is never moved.
        assert!(
            g.find_route(open, g.centre(8, 8).truncate(), m)
                .is_some_and(|r| r.moved_start.is_none())
        );
        // Neither search finding anything (a field of 9s but for the start's own pocket), the start
        // stays and the search from it finds no way: no route, and nothing moved.
        let mut lost = make(vec![9u8; 1600], 40);
        lost.set_kind(20, 20, 1);
        let at = lost.centre(20, 20).truncate();
        assert_eq!(lost.fan_search(at, Vec2::X, START_REACH, m), None);
        // The search finds nothing from a cell of 9; the last fallback, a straight line (here no wall stops it).
        assert!(lost.search(lost.cell_of(at), (20, 30), m).is_none());
        assert!(
            lost.find_route(at, lost.centre(20, 30).truncate(), m)
                .is_some_and(|r| r.moved_start.is_none() && r.points.len() == 2)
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
            .find_path(g.centre(8, 1).truncate(), g.centre(8, 8).truncate())
            .expect("round the wall");
        assert!(path.len() > 2);
        // A kind 7 cell is stepped onto only at a cost, a kind 8 not at all: a one-cell gap of 7 in a
        // wall of 8 is crossed (a shut door), a wall of 8 is not (the walk ends at its foot).
        let mut door = make(vec![0u8; 100], 10);
        for r in 0..10 {
            door.set_kind(r, 5, 8);
        }
        let (a, b) = (door.centre(5, 1).truncate(), door.centre(5, 8).truncate());
        assert!(door.search((5, 1), (5, 8), Mover::default()).is_none());
        let foot = door.find_path(a, b).expect("as near as it goes");
        assert_eq!(door.cell_of(foot.last().unwrap().truncate()).1, 4);
        door.set_kind(5, 5, 7);
        let cells = door.search((5, 1), (5, 8), Mover::default()).expect("through the door");
        assert!(cells.contains(&(5, 5)));
        // RequestPath answers 6 for it: the barred cell, no path (and a click's walk goes nowhere).
        let route = door.find_route(a, b, Mover::default()).expect("an answer");
        assert!(route.points.is_empty());
        assert_eq!(route.barred.map(|p| door.cell_of(p)), Some((5, 5)));
        assert!(door.find_path(a, b).is_none());
        // A kind 9 start cannot be stepped from, and none is stepped onto.
        assert!(door.search((5, 1), (5, 5), Mover::default()).is_some());
        let mut pit = make(vec![0u8; 100], 10);
        pit.set_kind(5, 5, 9);
        assert!(pit.search((5, 5), (5, 8), Mover::default()).is_none());
        assert!(pit.search((5, 8), (5, 5), Mover::default()).is_none());
    }

    /// A row of five 5-cell blocks over a 25 by 25 grid, each with one region whose entrance is the middle of its edge
    /// toward the next (the coarse level of the engine's file in the small): a coarse route runs through the blocks'
    /// entrances in order. Entrance cells are (row 2, column 7), (2, 12) and (2, 17) for the middle three; the end blocks'
    /// are the start's and the goal's own cells.
    fn row_of_blocks() -> WalkGrid {
        let mut g = make(vec![0u8; 625], 25);
        let cells = [(2, 2), (2, 7), (2, 12), (2, 17), (2, 22)];
        let blocks: Vec<Vec<daolib_sys::Entrance>> = (0..25u32)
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
                vec![daolib_sys::Entrance {
                    column,
                    row,
                    edges,
                    parent: -1,
                }]
            })
            .collect();
        g.levels = vec![GridLevel {
            block_cells: 5,
            columns: 5,
            rows: 5,
            blocks,
        }];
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
        let (a, b) = (g.centre(2, 1).truncate(), g.centre(2, 23).truncate());
        let route = g.find_route(a, b, Mover::default()).expect("an answer");
        assert!(route.points.is_empty());
        assert_eq!(route.barred.map(|p| g.cell_of(p)), Some((2, 8)));
        // No door, no 6.
        let open = row_of_blocks();
        assert!(
            open.search_route((2, 1), (2, 23), Mover::default())
                .expect("a search")
                .barred
                .is_none()
        );
    }

    #[test]
    fn the_straight_walk_minds_class_stamps_counters_and_height() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).truncate(), g.centre(5, 8).truncate());
        let class0 = Mover { size: 0.5, class: 0 };
        let class1 = Mover { size: 0.5, class: 1 };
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
        let spot = g.centre(5, 5).truncate();
        let near = spot + Vec2::new(0.1, 0.0);
        g.set_kind(4, 4, 7);
        assert!(!g.direct(spot, near, class0));
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        assert!(g.direct(spot, near, class0));
        assert!(!g.direct(spot, near, Mover { size: 0.8, class: 0 }));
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
        h.heights[5 * 10 + 4] = 1;
        assert!(!h.direct(a, b, class0));
        // The class's stamp costs the search, and the other class's does not.
        let mut s = make(vec![0u8; 100], 10);
        s.set_kind(5, 4, 6);
        assert!(s.step_cost((5, 4), false, class0) > s.step_cost((5, 4), false, class1));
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
        let mut g = make(vec![0u8; 400], 20);
        let at = g.centre(10, 10).truncate();
        let m = Mover::default();
        assert_eq!(g.get_safe_location(at, 0.0, 5.0, m, false), Some(at));
        for r in 8..=12 {
            for c in 8..=12 {
                g.set_kind(r, c, 8);
            }
        }
        // The blocked box reaches 1.25 m and a cell of 0.5 m more by IsFree's reach: the first free
        // ring point is on a ring over 1 m out, on the low-y side.
        let found = g
            .get_safe_location(at, 0.0, 5.0, m, false)
            .expect("free ground past the box");
        assert!(g.is_free(found, m.size));
        assert!(found.y <= at.y, "ties go to the low-y row");
        assert!((found - at).abs().max_element() > 1.0);
        assert_eq!(g.get_safe_location(at, 0.0, 1.0, m, false), None);
        // A min radius skips the centre and the rings under it.
        let free = make(vec![0u8; 400], 20);
        let p = free.get_safe_location(at, 1.0, 5.0, m, false).unwrap();
        assert_eq!((p - at).abs().max_element(), 1.0);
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
        g.heights = vec![0; (columns * 8) as usize];
        let wide = 2 * n;
        let block = |c: i32, r: i32| (c + wide * r) as u32;
        let first: Vec<Vec<daolib_sys::Entrance>> = (0..2 * wide)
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
                vec![daolib_sys::Entrance {
                    column,
                    row,
                    edges,
                    parent: r,
                }]
            })
            .collect();
        let second: Vec<Vec<daolib_sys::Entrance>> = (0..n as u32)
            .map(|k| {
                (0..2u8)
                    .map(|e| {
                        let edges = [k.checked_sub(1), (k + 1 < n as u32).then_some(k + 1)]
                            .into_iter()
                            .flatten()
                            .map(|b| (b, e))
                            .collect();
                        daolib_sys::Entrance {
                            column: 8 * k as i32 + 4,
                            row: 4 * e as i32 + 1,
                            edges,
                            parent: -1,
                        }
                    })
                    .collect()
            })
            .collect();
        g.levels = vec![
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
        ];
        g
    }

    #[test]
    fn an_entrances_parent_is_the_second_level_block_over_it_and_its_entrance_there() {
        let g = strip(4);
        assert_eq!(g.super_node((block_at(&g, 5, 0), 0)), Some((2, 0)));
        assert_eq!(g.super_node((block_at(&g, 5, 1), 0)), Some((2, 1)));
        // A grid of one level has no parents.
        assert_eq!(make(vec![0u8; 100], 10).super_node((0, 0)), None);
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
        let route = g.super_route(a, b, start, goal).expect("a super route");
        assert_eq!(route.len(), 8);
        assert!(route.iter().all(|&(_, e)| e == 0));
        // Eight nodes are over five: the first level keeps to the upper chain though the lower costs it less.
        let Coarse::Route(cells) = g.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert_eq!(cells.len(), 16);
        assert!(cells.iter().all(|c| c.0 < 4), "{cells:?}");
        let mut one = g.clone();
        one.levels.truncate(1);
        let Coarse::Route(free) = one.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert!(free.iter().any(|c| c.0 >= 4), "{free:?}");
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
        // route[15] is second-level block 15: its first-level entrance is the top left child's (block 30 of the upper row).
        let Coarse::Midway(cells) = g.coarse_route(start, goal) else {
            panic!("a plan to the middle");
        };
        assert_eq!(cells.last(), Some(&(1, 4 * 30 + 2)));
        assert_eq!(g.entrance_under((15, 0)), Some((block_at(&g, 30, 0), 0)));
        assert_eq!(g.entrance_under((15, 1)), Some((block_at(&g, 30, 1), 0)));
        // The search asks again from there and gets to the goal.
        let found = g.search_route(start, goal, Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none());
        assert_eq!(found.cells.last(), Some(&goal));
        assert!(found.cells.contains(&(1, 4 * 30 + 2)));
        // 25 nodes are planned whole.
        let g = strip(25);
        assert!(matches!(g.coarse_route((1, 1), (1, 8 * 25 - 3)), Coarse::Route(_)));
    }
}
