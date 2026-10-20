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
//!   of kind 9 and up. The fine search is the stricter of the two (it cannot step from a 9 or onto
//!   an 8 or a 9), so a path it finds is one the coarse level finds and one it does not is the
//!   coarse level's 8 as well: the coarse blocks (`levels`) are not walked here.
//!
//! [`WalkGrid::find_route`] is RequestPath's order (0x0073EA80) over those. The search is Paragon's
//! own flat A* over the cells with the engine's step rules and costs; its tie-breaks and the
//! hierarchical walk over `levels` are not matched. Not ported: creature stamps (`PlaceObstacle`
//! 0x006A3BC0, so no cell is 5 or 6 in play and there is no own stamp to lift before the search,
//! LiftObstacle 0x00A627D0; [`Mover::class`] and the kind 5 and 6 tests are the hooks), the crowding
//! ring (bits 6 and 7, written by the same) and the physics rays (stand-ins are marked).

use bevy::prelude::*;
use daolib_sys::{Grid, GridLevel};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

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
    /// The spot's 5th argument (ApproachMelee's second ask, after a path blocked by the placeable itself): no
    /// IsFree test of the spots.
    pub skip_free: bool,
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
    /// The engine's answer 6 (`PATH_ACTION_REQUIRED`): the fine search's path goes through a cell of kind 7, a
    /// shut door's, which RequestPath refuses (0x00A4D1F0, which answers 6 and notes the barred cell when
    /// the cell of the path's first element is kind 7). The cell's middle; `points` is then empty, as the
    /// engine's path is cleared. The creature's PathBlocker (0x006A7E10) names the placeable over it
    /// ([`WalkGrid::stamper`]), the object the scripts are then told to use. Inferred: that the cell
    /// of the path's first element is the first kind 7 cell the search crosses (the vector's order is not
    /// read) and that the cell the walk starts on is not counted.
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
    /// 0x0074F240 then takes the first of the line spot, the near side and the far side that is free ([`WalkGrid::is_free`], the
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
            .find(|p| (ring.skip_free || self.is_free(*p, m.size)) && (!ring.door || sees(*p)));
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
        self.search_best(start, goal, m)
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
    pub fn search_best(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<(Vec<(i32, i32)>, bool)> {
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
            for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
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
        if end == start {
            return None;
        }
        let mut cells = vec![end];
        let mut i = at(end.0, end.1);
        while came[i] != u32::MAX {
            i = came[i] as usize;
            cells.push(((i as i32) / self.columns, (i as i32) % self.columns));
        }
        cells.reverse();
        Some((cells, complete))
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
        let Some((cells, complete)) = self.search_best(a, b, m) else {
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
        // Answer 6: the search's path crosses a shut door's cell (kind 7, stepped onto at +8 by the fine search:
        // see [`Route::barred`]); no path is made.
        if let Some(&(r, c)) = cells.iter().skip(1).find(|&&(r, c)| self.kind(r, c) == 7) {
            let at = self.centre(r, c);
            return Some(Route {
                points: Vec::new(),
                moved_start,
                barred: Some(Vec2::new(at.x, at.y)),
            });
        }
        // A goal the search could not reach: the path ends at the nearest cell it could (see [`WalkGrid::search_best`]),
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
}
