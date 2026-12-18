//! `CCArea`'s placement searches: `IsLocationSafe`, `FanSearch`, `GetSafeLocation`, `NearestFree`, `WalkLine`.

use crate::grid::WalkGrid;
use crate::path_search::Mover;
use paragon_math::math::Vec2;
use paragon_math::math::angle::degrees_to_radians;
use paragon_math::math::{TOLERANCE, Vec3};
use paragon_math::random::Randoms;

/// What NearestFree adds to the distance before it counts a row's points (the double at 0x00B1B7D8, 0x0073E90A), so a
/// distance a hair under a whole number of steps still counts it.
const DISTANCE_SLACK: f32 = 0.01;

/// The span of FanSearch's jitter in whole degrees: the 60 its draw is taken modulo (`CCArea::FanSearch` 0x0073DF70, at
/// 0x0073E0E1 to 0x0073E0EC).
pub const JITTER_SPAN: u32 = 60;
/// What FanSearch takes off its jitter's draw: 45 (0x0073DF70, at 0x0073E0E1 to 0x0073E0EC).
pub const JITTER_OFFSET: i32 = 45;
/// The full turn FanSearch multiplies its step by for the angle between candidates: the double 360 at 0x00AF2658
/// (`FMUL` at 0x0073E063).
const FAN_TURN: f32 = 360.0;
/// What FanSearch multiplies the distance by under that product: the double 8 at 0x00B1B7C8 (`FMUL` at 0x0073E074), so
/// candidates at a distance are an eighth of the step's share of the circle apart.
const FAN_DISTANCE_SCALE: f32 = 8.0;
/// The least angle between FanSearch's candidates, whole degrees (`CMP EAX, 0x5` at 0x0073E08B).
const FAN_ANGLE_MIN: i32 = 5;
/// The greatest angle between FanSearch's candidates, whole degrees (`CMP EAX, 0x78` at 0x0073E086 and 0x0073E09A).
const FAN_ANGLE_MAX: i32 = 120;
/// The angle a candidate must be over for FanSearch to try its mirror on the other side (`CMP EBX, 0x5`, `JLE` at
/// 0x0073E1E9): the center and candidates within 5 degrees of it are tried once.
const FAN_MIRROR_OVER: i32 = 5;

/// How far a party member's arrival is looked for a safe place (GetSafeLocation 0x0073E370 as
/// 0x006C73C0 calls it, the constant at 0x00AE72FC).
pub const ARRIVAL_REACH: f32 = 20.0;

/// The physics scene's answers the walk grid's searches ask of the host: the level's shapes and the placeables', and
/// the creatures' controllers for the one ray that sees them. With no scene (a grid alone), nothing is cast: every line
/// is clear and a point's height is the grid's.
pub trait Scene<P = f32> {
    /// `GroundHeight` (0x00685430): the ground's height under a point, asked at the point's z; that z where nothing is
    /// met.
    fn ground_height(&self, at: Vec3) -> f32;

    /// With creatures excluded, whether the segment between
    /// two points meets none of the level's or the placeables' shapes (GetSafeLocation's reachable ray at 0x0073E575,
    /// the fan search's at 0x0073E1DC and 0x0073E2C9).
    fn segment_clear_except_creatures(&self, from: Vec3, to: Vec3) -> bool;

    /// Whether a mover of width `radius` walks the straight line between two points ([`walk_line`])
    /// through the level's shapes, its three segments raised by `lift` (WalkLine's fourth argument, which it hands each
    /// `WalkSegment` 0x00685790 as the segment's lift: [`walk_segment`]) and climbing `clearance` at most (the area
    /// grid's, `GetGridClearance` 0x0067C950: `AreaGrids::clearance`).
    /// RequestPath's last fallback lifts by [`WALK_SEGMENT_LIFT`] (0x0073EE88), `UpdateController`'s move of a creature
    /// with no controller by its height (`crate::ai::movement::no_capsule_move`).
    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool;

    /// `CCArea::IsLocationSafe`'s ray at a candidate (0x0073DEA1 to 0x0073DF06 over 0x0067CFA0): across the probe's
    /// footprint at `at`, clear where its closest hit is nothing or the mover's own controller, and no creature of the
    /// probe's stands there.
    fn location_ray_clear(&self, probe: &P, at: Vec3) -> bool;

    /// `World::OverlapSphereNearest` (0x006493E0) as GetSafeLocation asks it (0x0073E433 to 0x0073E481): whether a
    /// sphere of `radius` about `centre` touches no shape of the scene under `mask`. A scene with no physics world
    /// touches nothing.
    fn sphere_clear(&self, centre: Vec3, radius: f32, mask: u32) -> bool;
}

/// Without level physics a point retains its height. Only a probe carrying collision data can test the ray.
pub struct GridAlone;

impl<P: Probe> Scene<P> for GridAlone {
    fn ground_height(&self, at: Vec3) -> f32 {
        at.z
    }

    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }

    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        true
    }

    fn location_ray_clear(&self, probe: &P, at: Vec3) -> bool {
        probe.grid_ray_clear(at)
    }

    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// What a caller asks `CCArea::GetSafeLocation` (0x0073E370) for, besides the point and the probe: its rings' least and
/// greatest radius (its 9th and 4th arguments), whether a candidate must be reachable by a ray from the point (its
/// 5th), and whether the point is first put on the ground (its 7th). The mover's radius is the probe's
/// ([`Probe::half`]): the exe's one value, the path's `parameters->radius`, which IsLocationSafe halves for its end
/// test and casts its ray across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafeLocationAsk {
    pub min_radius: f32,
    pub max_radius: f32,
    pub reachable: bool,
    pub snap: bool,
}

/// The mask of the sphere GetSafeLocation tests at a blocked point under the reachable flag (pushed at 0x0073E447).
pub const SAFE_SPHERE_MASK: u32 = 0x0201_1124;
/// The sphere's greatest radius: the probe's half, but no more than the float at 0x00ADEEA8 (compared through the
/// double at 0x00B1B7D0).
pub const SAFE_SPHERE_RADIUS: f32 = 0.15;
/// How far above the ground the sphere's centre is lifted besides its radius: the double 0.5 at 0x00AE70F8
/// (0x0073E451).
const SAFE_SPHERE_LIFT: f32 = 0.5;

/// The centre of GetSafeLocation's sphere over `point`: lifted by [`SAFE_SPHERE_LIFT`], the radius and [`TOLERANCE`]
/// summed on the x87 stack in that order (0x0073E451-0x0073E465) and stored as a float (0x0073E46B), then added to the
/// point as a vector (`ADDPS` at 0x0073E478).
fn safe_sphere_centre(point: Vec3, radius: f32) -> Vec3 {
    let lift = SAFE_SPHERE_LIFT + radius + TOLERANCE;
    point + Vec3::new(0.0, 0.0, lift)
}

/// The lift RequestPath passes WalkLine (0x00685920) for its segments: the float at 0x00B1B7B4, pushed at 0x0073EED4
/// and handed on to each `CCArea::WalkSegment` (0x00685790).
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

/// `CCArea::WalkLine` (0x00685920; DAOLib dev/PATHFINDING.md section 1): the segment from `from` to `to` and its
/// two parallels half of `radius` to either side, each tested by 0x00685790; clear only where all three are, the
/// first that fails ending it. RequestPath's last fallback (0x0073EEFF) gives the stamp radius max(0.6 x
/// PersonalSpace, 0.1) (the controller's +4: the sides about 0.3 x PersonalSpace out) and the lift
/// [`WALK_SEGMENT_LIFT`]; `UpdateController`'s move of
/// a creature with no controller (0x006B6880) its appearance's radius and its height. The side offset is the
/// flattened direction made unit (`Vector4::Normalized` 0x00451A30) turned to (-dy, dx), times `radius`, divided by
/// 2.0 (0x004D47E0 with 0x00AE1998).
pub fn walk_line(
    from: Vec3,
    to: Vec3,
    radius: f32,
    lift: f32,
    clearance: f32,
    ground_height: impl Fn([f32; 3]) -> Option<f32>,
    clear: impl Fn([f32; 3], [f32; 3]) -> bool,
) -> bool {
    let direction = (to - from).xy().normalized();
    let side = Vec3::new(-direction.y, direction.x, 0.0) * radius * 0.5;
    [Vec3::ZERO, side, -side].into_iter().all(|offset| {
        walk_segment(
            (from + offset).to_array(),
            (to + offset).to_array(),
            lift,
            clearance,
            &ground_height,
            &clear,
        )
    })
}

impl WalkGrid {
    /// `CCArea::IsLocationSafe` (0x0073DE70, creatureCheck 0) at a point, over the scene given: the grid's IsFree there
    /// with the probe's half radius halved (0x0073DE94 to 0x00A62A90; no stamps), then the one ray across the footprint
    /// (0x0073DF06 to 0x0067CFA0, [`Scene::location_ray_clear`]). With no scene, see [`GridAlone`].
    pub fn is_location_safe_in<P: Probe>(&self, scene: Option<&dyn Scene<P>>, at: Vec3, probe: &P) -> bool {
        // IsFree at the half radius, then the one ray.
        let free = self.is_free(at.xy(), probe.half()); // 0x0073DE94 -> 0x00A62A90
        free && scene.unwrap_or(&GridAlone).location_ray_clear(probe, at)
    }

    /// RequestPath's last fallback (0x0073EE88 to 0x0073EF5E, DAOLib dev/PATHFINDING.md section 1), taken when the
    /// search answers none of 1, 2, 3, 4, 6 or 7: the ends' heights within 0.5 m, the test `<=` (fcomp with 0x00B1B7B4,
    /// `test ah,0x41; jp`: only a difference over 0.5, or a NaN, skips it), and WalkLine (0x00685920) clear through the
    /// level's shapes ([`Scene::walk_line`]) with the controller's +4, the stamp radius max(0.6 x PersonalSpace, 0.1)
    /// ([`Mover::stamp_radius`], 0x00A62730), and the grid's clearance (AreaGridClearance, 0 where the layout has no
    /// field 3089, as core reads it; 1.0 only with no grid, never here). With no `scene` the line is clear (0x006851D0
    /// answers 1 with no physics world). The ends are the search's own, each with its height. On a clear line the engine
    /// clears the path (`MovementPath::Clear` 0x00A62F30, the call at 0x0073EF10: its start, goal and found mark emptied)
    /// before SetStart and SetGoal; the caller here builds the two-point path afresh.
    pub fn walk_line<P: Probe>(&self, a: Vec3, b: Vec3, m: Mover, scene: Option<&dyn Scene<P>>) -> bool {
        const HEIGHTS: f32 = 0.5;
        (a.z - b.z).abs() <= HEIGHTS
            && scene.is_none_or(|g| g.walk_line(a, b, m.stamp_radius(), WALK_SEGMENT_LIFT, self.clearance))
    }

    /// `CCArea::NearestFree` (0x0073E7F0, DAOLib dev/PATHFINDING.md) about `at` along `dir`, over the host's `scene`
    /// (none: the grid alone, [`GridAlone`]), each candidate IsLocationSafe's (0x0073DE70 with creatureCheck 0,
    /// [`Self::is_location_safe_in`]: IsFree at half the probe's radius, then the ray across its footprint):
    ///
    /// 1. The first probe is one step (half a cell) along `dir` (flattened and made a unit by `Vector3::Normalized`
    ///    0x00451A30: one of squared length 1e-6 or less is (1, 0, 0)), its z the ground under it asked from `at`'s own
    ///    z (`GetGroundHeight` 0x0073D520 at 0x0073E875: the step's z is 0), and it is the answer as it stands
    ///    (0x0073E8B1).
    /// 2. A step not above 0 ends the search (0x0073E8C6: the probe written out, 0 answered).
    /// 3. The rows: for d = step, 2 step, ... while d <= `reach` (d a float sum), n = trunc((d + 0.01) / step)
    ///    ([`DISTANCE_SLACK`]) and k from -n to +n the point `at + dir d + k (dir.y, -dir.x)`, k in metres (0x0073E961
    ///    to 0x0073E988), so a row is 2n + 1 points a metre apart, each tested at the grid's height there (0x0073E9C5)
    ///    and the first safe put on the ground from that height.
    /// 4. The rows exhausted (0x0073EA10 not taken), GetSafeLocation ([`Self::get_safe_location`]) within the same
    ///    reach, snap 1 (pushed at 0x0073EA32) and a least radius of 0, whose answer and `out` are NearestFree's. Its
    ///    reachable flag is NearestFree's own sixth argument (pushed from [EBP + 0x18] at 0x0073EA35), which every
    ///    caller passes as 0 (SnapToGround at 0x006B187B, RequestPath at 0x0073EC6E and 0x0073ED0F,
    ///    PartyFollow::SlotLocation at 0x007606D9, PlainApproachGoal at 0x007A32E2 and 0x007A3323).
    ///
    /// What it answered and wrote as GetSafeLocation's ([`SafeSearch`]): found (1, `out` written); stopped (0, `out`
    /// written: the first probe where the step is not above 0, or the point on the ground where the last search
    /// stopped); nothing (0, `out` untouched).
    pub fn nearest_free<P: Probe>(
        &self,
        scene: Option<&dyn Scene<P>>,
        at: Vec3,
        dir: Vec2,
        reach: f32,
        probe: &P,
    ) -> SafeSearch {
        let scene = scene.unwrap_or(&GridAlone);
        let safe = |p: Vec3| self.is_location_safe_in(Some(scene), p, probe);
        let dir = dir.normalized();
        let step = self.cell * 0.5;
        let first = at.xy() + dir * step;
        let first = first.extend(scene.ground_height(first.extend(at.z)));
        if safe(first) {
            return SafeSearch::Found(first); // 0x0073E8B1
        }
        if step <= 0.0 {
            return SafeSearch::Stopped(first); // 0x0073E8C6
        }
        let across = Vec2::new(dir.y, -dir.x);
        let mut d = step;
        while d <= reach {
            let n = ((d + DISTANCE_SLACK) / step) as i32;
            for k in -n..=n {
                let p = at.xy() + dir * d + across * k as f32;
                let candidate = p.extend(self.cell_height(p)); // 0x0073E9C5
                if safe(candidate) {
                    return SafeSearch::Found(p.extend(scene.ground_height(candidate)));
                }
            }
            d += step;
        }
        let ask = SafeLocationAsk {
            min_radius: 0.0,
            max_radius: reach,
            reachable: false,
            snap: true,
        };
        self.get_safe_location(Some(scene), at, ask, probe)
    }

    /// The engine's FanSearch (0x0073DF70, DAOLib dev/PATHFINDING.md), the start's first resort. For d from min(step,
    /// `reach`) growing by step (half a cell) while d <= `reach` (the search ends when d exceeds it): the angle
    /// increment is clamp(trunc(360 step / (8 d)), 5, 120) degrees (0x0073E05F to 0x0073E0A9); the jitter, drawn once
    /// per d, is `rand % 60 - 45`, a whole number (0x0073E0E1 to 0x0073E0EC); the candidate angles are a = 0, inc, 2
    /// inc, ... below 180 degrees, each `at + d rotate(dir, radians(jitter + a))`, then, for a > 5 only, the mirror
    /// with `radians(jitter - a)`. A candidate wins when it is free ([`WalkGrid::is_free`]) and passes `safe`,
    /// IsLocationSafe's ray (0x0073DE70 step 2, called at 0x0073E1B4 and 0x0073E2A1, with the candidate at the start's grid height,
    /// 0x0073E022), and then `line`, the segment ray from the start to it (`IsSegmentClearExceptMover` with its flag
    /// set, called at 0x0073E1DC and 0x0073E2C9, both ends at their grid heights, 0x0073E1C4 and 0x0073E2B1: a wall or
    /// a shut door between the start and the candidate refuses it). The jitter is drawn inline from the engine's stream
    /// at 0x00C36C10 (`Randoms::symmetric_stream_below`), the one stream `RandomSymmetric` and the jump's landing angle
    /// share.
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
        self.fan_search_map(start, dir, reach, m.stamp_radius(), rng, |p| {
            (safe(p) && line(p)).then_some(p)
        })
    }

    /// Visit free candidates in fan order, keeping the first accepted result and any height
    /// determined while testing its segment.
    pub(super) fn fan_search_map<T>(
        &self,
        start: Vec2,
        dir: Vec2,
        reach: f32,
        radius: f32,
        rng: &mut Randoms,
        accept: impl Fn(Vec2) -> Option<T>,
    ) -> Option<T> {
        // The direction's x and y made a unit by `Vector3::Normalized` (0x00451A30 at 0x0073DFF0): (1, 0) for one of
        // squared length 1e-6 or less.
        let dir = dir.normalized();
        let step = self.cell * 0.5;
        if step <= 0.0 {
            return None;
        }
        let mut d = step.min(reach);
        while d <= reach {
            // The step's share of a full turn over the scaled distance, truncated (0x0073E05F to 0x0073E081) and held
            // between the two bounds (0x0073E086 to 0x0073E0A9).
            let inc = ((step * FAN_TURN / (d * FAN_DISTANCE_SCALE)) as i32).clamp(FAN_ANGLE_MIN, FAN_ANGLE_MAX);
            // Improvement over the exe (#505, a69597c6d): vanilla FanSearch (0x0073DF70) adds its degree jitter to a
            // radian sweep (0x0073E147, 0x0073E21D), turning the fan by -45 to 14 radians; Paragon sums both in
            // degrees and converts once for RotateAboutAxis.
            let jitter = rng.symmetric_stream_below(JITTER_SPAN) as i32 - JITTER_OFFSET;
            let mut a = 0;
            while a < 180 {
                for (side, degrees) in [jitter + a, jitter - a].into_iter().enumerate() {
                    if side == 1 && a <= FAN_MIRROR_OVER {
                        continue;
                    }
                    let radians = degrees_to_radians(degrees as f32);
                    let p = start + dir.extend(0.0).rotate_about_axis(Vec3::Z, radians).xy() * d;
                    if self.is_free(p, radius)
                        && let Some(found) = accept(p)
                    {
                        return Some(found);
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
    pub fn ring(at: Vec2, r: f32, step: f32) -> Vec<Vec2> {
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

    /// `CCArea::GetSafeLocation` (0x0073E370) whole, over the host's `scene` (none: the grid alone, [`GridAlone`]), and
    /// what it wrote ([`SafeSearch`]). Safe is IsLocationSafe's (0x0073DE70 with creatureCheck 0,
    /// [`Self::is_location_safe_in`]: IsFree at half the probe's radius, then the ray across its footprint). In its
    /// order:
    /// 1. With `snap`, the point is put on the ground (`GroundHeight` 0x0073D520 from its own z); without, it keeps its
    ///    z.
    /// 2. With a least radius of 0, a point that is safe is the answer as it stands (0x0073E3E5).
    /// 3. Under the reachable flag, a sphere of the probe's half (at most [`SAFE_SPHERE_RADIUS`]) lifted above the
    ///    point that touches a shape ends the search there (0x0073E496, answer 0 with the point written).
    /// 4. A grid of no cell size ends it likewise (0x0073E4C1 to 0x0073E4D1).
    /// 5. Square rings about the point from the least radius (a step, half a cell, where it is 0) while within the
    ///    greatest, a step more each, each point in [`WalkGrid::ring`]'s order: safe at the grid's height there
    ///    (0x0073E5CC) and, under the reachable flag, the segment from the point as given to it clear (0x0073E575,
    ///    [`Scene::segment_clear_except_creatures`], asked only of a safe one); the first found is put on the ground
    ///    from the grid's height (0x0073E675, 0x0073E75B). None found: answer 0, nothing written.
    pub fn get_safe_location<P: Probe>(
        &self,
        scene: Option<&dyn Scene<P>>,
        at: Vec3,
        ask: SafeLocationAsk,
        probe: &P,
    ) -> SafeSearch {
        let scene = scene.unwrap_or(&GridAlone);
        let safe = |p: Vec3| self.is_location_safe_in(Some(scene), p, probe);
        let centre = at.xy();
        let point = centre.extend(if ask.snap { scene.ground_height(at) } else { at.z });
        if ask.min_radius == 0.0 && safe(point) {
            return SafeSearch::Found(point);
        }
        if ask.reachable {
            let radius = probe.half().min(SAFE_SPHERE_RADIUS);
            if !scene.sphere_clear(safe_sphere_centre(point, radius), radius, SAFE_SPHERE_MASK) {
                return SafeSearch::Stopped(point);
            }
        }
        let step = self.cell * 0.5;
        if step <= 0.0 {
            return SafeSearch::Stopped(point);
        }
        let mut r = if ask.min_radius > 0.0 { ask.min_radius } else { step };
        while r <= ask.max_radius {
            for p in Self::ring(centre, r, step) {
                let candidate = p.extend(self.cell_height(p));
                if safe(candidate) && (!ask.reachable || scene.segment_clear_except_creatures(at, candidate)) {
                    return SafeSearch::Found(p.extend(scene.ground_height(candidate)));
                }
            }
            r += step;
        }
        SafeSearch::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0073E451-0x0073E478: the lift is 0.5, the radius and the double at 0x00AE09B0 (the float 1e-6 widened) summed
    /// before the one store, then added to the point: over a point at 0 with the greatest radius, 0.65000099, where the
    /// point and radius summed first, then a lift of 0.5 + 1e-6 as a float, give 0.65000105.
    #[test]
    fn get_safe_location_0x0073e370_lifts_the_sphere_by_one_sum() {
        let centre = safe_sphere_centre(Vec3::new(1.0, 2.0, 0.0), SAFE_SPHERE_RADIUS);
        assert_eq!((centre.x, centre.y), (1.0, 2.0));
        assert_eq!(centre.z.to_bits(), 0x3F26_6677);
        assert_ne!(centre.z, SAFE_SPHERE_RADIUS + (0.5_f32 + 1e-6_f32));
    }
}

/// A mover's footprint. Core supplies controller and creature collisions without copying them into the grid.
pub trait Probe {
    fn half(&self) -> f32;
    fn empty(half: f32) -> Self;
    fn grid_ray_clear(&self, at: Vec3) -> bool;
}

/// A radius alone has no physics scene to certify the ray (0x0067CFA0).
impl Probe for f32 {
    fn half(&self) -> f32 {
        *self
    }
    fn empty(half: f32) -> Self {
        half
    }
    fn grid_ray_clear(&self, _: Vec3) -> bool {
        false
    }
}

/// What `CCArea::GetSafeLocation` (0x0073E370) answered and wrote to its `out`, for the one caller that uses both (the
/// script command GETSAFELOCATION, 0x0065B0D0): the callers that only ask for a spot take [`SafeSearch::Found`] and
/// nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SafeSearch {
    /// Answer 1, `out` written: the point itself if it is safe, else the first safe point of the rings about it.
    Found(Vec3),
    /// Answer 0, `out` written: the point on the ground, where the search ended before the rings (the point is blocked
    /// by the level's geometry under the reachable flag's sphere test, returned at 0x0073E496; or the grid has no cell
    /// size, returned at 0x0073E4D1).
    Stopped(Vec3),
    /// Answer 0, `out` left as the caller had it: the rings held no safe point.
    Nothing,
}
