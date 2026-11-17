//! `CCArea`'s placement searches: `IsLocationSafe`, `FanSearch`, `GetSafeLocation`, `NearestFree`, `WalkLine`.

use crate::ai::movement::path_search::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::math::angle::RADIANS_PER_DEGREE;
use crate::random::Randoms;
use crate::world::placement::SafeProbe;
use crate::world::placement::SafeSearch;

/// What NearestFree adds to the distance before it counts a row's points (the double at 0x00B1B7D8, 0x0073E90A), so a
/// distance a hair under a whole number of steps still counts it.
const DISTANCE_SLACK: f32 = 0.01;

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

/// How far a party member's arrival is looked for a safe place (GetSafeLocation 0x0073E370 as
/// 0x006C73C0 calls it, the constant at 0x00AE72FC).
pub const ARRIVAL_REACH: f32 = 20.0;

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

    /// `World::OverlapSphereNearest` (0x006493E0) as GetSafeLocation asks it (0x0073E433 to 0x0073E481): whether a sphere of
    /// `radius` about `centre` touches no shape of the scene under `mask`. A scene with no physics world touches nothing.
    fn sphere_clear(&self, centre: Vec3, radius: f32, mask: u32) -> bool;
}

/// What a caller asks `CCArea::GetSafeLocation` (0x0073E370) for, besides the point and the probe: its rings' least and
/// greatest radius (its 9th and 4th arguments), the mover's stamp radius its end test halves, whether a candidate must be
/// reachable by a ray from the point (its 5th), and whether the point is first put on the ground (its 7th).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafeLocationAsk {
    pub min_radius: f32,
    pub max_radius: f32,
    pub stamp_radius: f32,
    pub reachable: bool,
    pub snap: bool,
}

/// The mask of the sphere GetSafeLocation tests at a blocked point under the reachable flag (pushed at 0x0073E447).
pub const SAFE_SPHERE_MASK: u32 = 0x0201_1124;
/// The sphere's greatest radius: the probe's half, but no more than the float at 0x00ADEEA8 (compared through the double
/// at 0x00B1B7D0).
pub const SAFE_SPHERE_RADIUS: f32 = 0.15;
/// How far above the ground the sphere's centre is lifted besides its radius: the float 0.5 at 0x00AE70F8 (0x0073E451)
/// and the float 1e-6 at 0x00AE09B0 (0x0073E465).
const SAFE_SPHERE_LIFT: f32 = 0.5 + 1e-6;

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

impl WalkGrid {
    /// `CCArea::IsLocationSafe` (0x0073DE70, creatureCheck 0) at a point, over the scene given: the grid's IsFree there
    /// with the probe's half radius halved (0x0073DE94 to 0x00A62A90; no stamps), then the one ray across the footprint
    /// (0x0073DF06 to 0x0067CFA0, [`Scene::location_ray_clear`]). With no scene nothing is cast, and only the probe's
    /// creatures can stand in the way.
    pub fn is_location_safe_in(&self, scene: Option<&dyn Scene>, at: Vec3, probe: &SafeProbe) -> bool {
        // IsFree at the half radius, then the one ray.
        let free = self.is_free_with(at.xy(), probe.half * 0.5, false, false); // 0x0073DE94 -> 0x00A62A90
        free && scene.map_or_else(|| probe.creatures_clear(at.xy()), |s| s.location_ray_clear(probe, at))
    }

    /// The height of the cell a point is in (`CCArea::GetGridHeightAt` 0x0073DE20): its one tail call is
    /// `Pathfinding::World::GetCellHeight` ([`Self::cell_height`], by `RowOfPoint` and `ColumnOfPoint`), so a point below the
    /// grid's base reads its first row or column's height, not 0.
    pub fn grid_height_at(&self, p: Vec2) -> f32 {
        self.cell_height(p) // CALL 0x0073DE3C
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
    pub(super) fn walk_line(&self, start: Vec2, goal: Vec2, m: Mover, scene: Option<&dyn Scene>) -> bool {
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

    /// `CCArea::GetSafeLocation` (0x0073E370) whole, over the host's physics `scene`, and what it wrote ([`SafeSearch`]).
    /// In its order:
    /// 1. With `snap`, the point is put on the ground (`GroundHeight` 0x0073D520 from its own z); without, it keeps its z.
    /// 2. With a least radius of 0, a point that is safe (IsLocationSafe 0x0073DE70: free, and the ray across the
    ///    footprint, [`Scene::location_ray_clear`]) is the answer as it stands (0x0073E3E5).
    /// 3. Under the reachable flag, a sphere of the probe's half (at most [`SAFE_SPHERE_RADIUS`]) lifted above the point
    ///    that touches a shape ends the search there (0x0073E496, answer 0 with the point written).
    /// 4. A grid of no cell size ends it likewise (0x0073E4C1 to 0x0073E4D1).
    /// 5. The rings ([`Self::get_safe_location_with`]), a candidate's ray at the grid's height there (0x0073E5CC) and, under
    ///    the reachable flag, the segment from the point as given to the candidate clear (0x0073E575); the first found is
    ///    put on the ground from the grid's height (0x0073E675, 0x0073E75B). None found: answer 0, nothing written.
    pub fn get_safe_location_in(
        &self,
        scene: &dyn Scene,
        at: Vec3,
        ask: SafeLocationAsk,
        probe: &SafeProbe,
    ) -> SafeSearch {
        let centre = at.xy();
        let z = if ask.snap { scene.ground_height(at) } else { at.z };
        let point = centre.extend(z);
        let ray = |p: Vec2| {
            let height = if p == centre { z } else { self.grid_height_at(p) };
            scene.location_ray_clear(probe, p.extend(height))
        };
        if ask.min_radius == 0.0 && self.is_free(centre, ask.stamp_radius) && ray(centre) {
            return SafeSearch::Found(point);
        }
        if ask.reachable {
            let radius = probe.half.min(SAFE_SPHERE_RADIUS);
            if !scene.sphere_clear(centre.extend(z + radius + SAFE_SPHERE_LIFT), radius, SAFE_SPHERE_MASK) {
                return SafeSearch::Stopped(point);
            }
        }
        if self.cell * 0.5 <= 0.0 {
            return SafeSearch::Stopped(point);
        }
        let reach = |p: Vec2| scene.segment_clear_except_creatures(at, p.extend(self.grid_height_at(p)));
        let reach: Option<&dyn Fn(Vec2) -> bool> = ask.reachable.then_some(&reach);
        match self.get_safe_location_with(centre, ask.min_radius, ask.max_radius, ask.stamp_radius, reach, &ray) {
            Some(found) => {
                SafeSearch::Found(found.extend(scene.ground_height(found.extend(self.grid_height_at(found)))))
            }
            None => SafeSearch::Nothing,
        }
    }

    /// `CCArea::NearestFree` (0x0073E7F0) as the snap of a moving creature and the approach's goal call it (0x006B18A9,
    /// 0x007A32E2), over the host's `scene`: [`Self::nearest_free_with`] with IsLocationSafe's ray, the point's own at its
    /// given z and any other candidate's at the grid's height (0x0073E9C5); the spot found put on the ground from that
    /// height. None where nothing within `reach` is safe.
    pub fn nearest_free_in(
        &self,
        scene: &dyn Scene,
        at: Vec3,
        toward: Vec2,
        reach: f32,
        mover: Mover,
        probe: &SafeProbe,
    ) -> Option<Vec3> {
        let centre = at.xy();
        let seed = |p: Vec2| if p == centre { at.z } else { self.grid_height_at(p) };
        let ray = |p: Vec2| scene.location_ray_clear(probe, p.extend(seed(p)));
        let found = self.nearest_free_with(centre, toward, reach, mover, &ray)?;
        Some(found.extend(scene.ground_height(found.extend(seed(found)))))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::movement::path_search::UseRing;
    use crate::ai::pathfinding::request_path::Answer;
    use crate::ai::pathfinding::request_path::START_REACH;
    use crate::ai::pathfinding::tests_support::MIDDLE;
    use crate::ai::pathfinding::tests_support::OPEN_SIDE;
    use crate::ai::pathfinding::tests_support::fan_search;
    use crate::ai::pathfinding::tests_support::heighted;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::one_cell_patch;
    use crate::ai::pathfinding::tests_support::placed_counted;
    use crate::ai::pathfinding::tests_support::request_once;
    use std::sync::Arc;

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
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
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
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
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
