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
pub(crate) const JITTER_SPAN: u32 = 60;
/// What FanSearch takes off its jitter's draw: 45 (0x0073DF70, at 0x0073E0E1 to 0x0073E0EC).
pub(crate) const JITTER_OFFSET: i32 = 45;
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

    /// `CCArea::WalkLine` (0x00685920): whether a mover of width `radius` walks the straight line between two points
    /// through the level's shapes, its three segments raised by `lift` (WalkLine's fourth argument, which it hands each
    /// `WalkSegment` 0x00685790 as the segment's lift: [`walk_segment`]) and climbing `clearance` at most (the area
    /// grid's, `GetGridClearance` 0x0067C950: [`World::grid_clearance`](crate::world::World::grid_clearance)).
    /// RequestPath's last fallback lifts by [`WALK_SEGMENT_LIFT`] (0x0073EE88), `UpdateController`'s move of a creature
    /// with no controller by its height ([`crate::ai::movement::no_capsule_move`]).
    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool;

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
        (a.z - b.z).abs() <= HEIGHTS
            && scene.is_none_or(|g| g.walk_line(a, b, m.stamp_radius(), WALK_SEGMENT_LIFT, self.clearance))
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
    pub(crate) fn ring(at: Vec2, r: f32, step: f32) -> Vec<Vec2> {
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
