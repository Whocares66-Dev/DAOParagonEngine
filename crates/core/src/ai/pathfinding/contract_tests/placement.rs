//! `CCArea`'s placement searches over the walk grid: the grid's height at a point (`GetGridHeightAt` 0x0073DE20), whether
//! a mover may stand at a point (`IsLocationSafe` 0x0073DE70), the nearest free place along a way (`NearestFree`
//! 0x0073E7F0), the fan about a blocked start (`FanSearch` 0x0073DF70), the square rings about a point (`GetSafeLocation`
//! 0x0073E370), and the physics walk line (`WalkSegment` 0x00685790, `GetGridClearance` 0x0067C950).

use super::WALL;
use crate::ai::pathfinding::contract_support::*;
use crate::ai::pathfinding::placement::{JITTER_OFFSET, JITTER_SPAN, SafeLocationAsk, WALK_SEGMENT_LIFT, walk_segment};
use crate::ai::pathfinding::request_path::{Answer, START_REACH};
use crate::math::angle::RADIANS_PER_DEGREE;
use crate::world::placement::{Disc, SafeSearch};

/// How near a found point must be to the one a requirement names: the float sums of the cell middles.
const NEAR: f32 = 1e-4;

fn assert_near(p: Vec2, q: Vec2) {
    assert!(p.distance(q) < NEAR, "{p:?} against {q:?}");
}

/// A grid of 0.5 m cells, 40 a side, all walls but the cells given (row, column).
fn blocked_but(free: &[(i32, i32)]) -> WalkGrid {
    let mut g = make(vec![8u8; 40 * 40], 40);
    for &(row, column) in free {
        g.set_kind(row, column, 0);
    }
    g
}

/// An open grid of `side` square.
fn open_of(side: i32) -> WalkGrid {
    make(vec![0u8; (side * side) as usize], side)
}

/// The probe of a mover of the default size: its movement parameters' radius, nothing else.
fn mover_probe() -> SafeProbe {
    SafeProbe {
        half: Mover::default().stamp_radius(),
        ..SafeProbe::default()
    }
}

/// A scene whose IsLocationSafe ray at a candidate is `ray` at its x and y and whose reach segment to it is `reach` at
/// its far end's; heights are the points' own, and no line or sphere meets anything.
struct ByRay<'a> {
    ray: &'a dyn Fn(Vec2) -> bool,
    reach: &'a dyn Fn(Vec2) -> bool,
}

/// Every candidate passes.
fn always(_: Vec2) -> bool {
    true
}

impl<'a> ByRay<'a> {
    fn ray(ray: &'a dyn Fn(Vec2) -> bool) -> Self {
        Self { ray, reach: &always }
    }
}

impl Scene for ByRay<'_> {
    fn ground_height(&self, at: Vec3) -> f32 {
        at.z
    }
    fn segment_clear_except_creatures(&self, _: Vec3, to: Vec3) -> bool {
        (self.reach)(to.xy())
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        true
    }
    fn location_ray_clear(&self, _: &SafeProbe, at: Vec3) -> bool {
        (self.ray)(at.xy())
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// A search's spot in x and y, none where it wrote none or stopped.
fn found_xy(search: SafeSearch) -> Option<Vec2> {
    match search {
        SafeSearch::Found(p) => Some(p.xy()),
        SafeSearch::Stopped(_) | SafeSearch::Nothing => None,
    }
}

/// NearestFree about `at` (on the ground at 0) over `scene` for the default mover, in x and y.
fn nearest(g: &WalkGrid, scene: Option<&dyn Scene>, at: Vec2, dir: Vec2, reach: f32) -> Option<Vec2> {
    g.nearest_free(scene, at.extend(0.0), dir, reach, &mover_probe())
        .map(|p| p.xy())
}

/// When the grid's height is asked at a point, the area shall immediately answer the cell's height, the first row's and
/// column's below the base, 0 past the far edge and 0 on a grid of no rows or columns. [GetGridHeightAt 0x0073DE20;
/// GetCellHeight 0x00A473A0: 0x00A473BB, 0x00A473C1; CellHeight 0x00A492D0]
#[test]
fn the_grid_height_is_the_cells_clamped_only_below_the_base() {
    let mut g = make(vec![0u8; 4], 2);
    g.heights = Arc::new(vec![4, 0, 0, 0]);
    g.height_unit = 0.5;
    assert_eq!(
        g.grid_height_at(Vec2::new(-3.0, -3.0)),
        2.0,
        "below the base: the first cell's"
    );
    assert_eq!(
        g.ground(Vec2::new(-3.0, -3.0)),
        2.0,
        "the ground by point is the same lookup"
    );
    let g = placed_counted();
    assert_eq!(g.grid_height_at(Vec2::new(101.3, 10.0)), 3.0, "the last column");
    assert_eq!(g.grid_height_at(Vec2::new(101.4, 10.0)), 0.0, "past the last column");
    assert_eq!(g.grid_height_at(Vec2::new(100.0, 10.9)), 0.0, "past the last row");
    for (rows, columns) in [(0, 2), (2, 0)] {
        assert_eq!(
            heighted(rows, columns, vec![16; 4]).grid_height_at(Vec2::new(0.25, 0.25)),
            0.0,
            "{rows} by {columns}"
        );
    }
}

/// When NearestFree looks along a way, the area shall answer the first free point its ray passes, in this order: a
/// half-cell probe, the rows ahead, the rings about the start. [NearestFree 0x0073E7F0: 0x0073E842, 0x0073E8B1; a row
/// at d a step further while within the reach (0x0073EA10), its points a metre apart from -n up, n = trunc((d + 0.01) /
/// half a cell); GetSafeLocation at 0x0073EA3E]
#[test]
fn nearest_free_tries_its_probe_then_its_rows_then_the_rings_about_the_start() {
    struct Case {
        name: &'static str,
        free: &'static [(i32, i32)],
        at: (i32, i32),
        dir: Vec2,
        reach: f32,
        found: Option<(i32, i32, Vec2)>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a row reaches 4 m across at d = 1: the cell 1 along, 3 across", free: &[(14, 12)], at: (20, 10), dir: Vec2::X, reach: 3.0, found: Some((20, 10, Vec2::new(1.0, -3.0))) },
        Case { name: "beyond the reach", free: &[(14, 12)], at: (20, 10), dir: Vec2::X, reach: 0.5, found: None },
        Case { name: "a zero way is +x: the probe on the free cell", free: &[(20, 20)], at: (20, 20), dir: Vec2::ZERO, reach: 3.0, found: Some((20, 20, Vec2::ZERO)) },
        Case { name: "k = -1 before k = +1", free: &[(22, 11), (18, 11)], at: (20, 10), dir: Vec2::X, reach: 3.0, found: Some((22, 11, Vec2::ZERO)) },
        Case { name: "a nearer row's far point before a farther row's middle", free: &[(24, 11), (20, 12)], at: (20, 10), dir: Vec2::X, reach: 3.0, found: Some((24, 11, Vec2::ZERO)) },
        Case { name: "a row at exactly the reach is tried", free: &[(20, 12)], at: (20, 10), dir: Vec2::X, reach: 1.0, found: Some((20, 12, Vec2::ZERO)) },
        Case { name: "a reach just under it stops a row short", free: &[(20, 12)], at: (20, 10), dir: Vec2::X, reach: 0.9, found: None },
        Case { name: "ground behind: the rings at 1 m", free: &[(20, 8)], at: (20, 10), dir: Vec2::X, reach: 1.0, found: Some((20, 8, Vec2::ZERO)) },
        Case { name: "ground behind past a reach of 0.9", free: &[(20, 8)], at: (20, 10), dir: Vec2::X, reach: 0.9, found: None },
    ];
    for case in cases {
        let g = blocked_but(case.free);
        // The zero-way row starts half a cell west of the free cell's middle, so its probe lands on it.
        let at = if case.dir == Vec2::ZERO {
            g.centre(case.at.0, case.at.1).xy() - Vec2::X * (g.cell * 0.5)
        } else {
            g.centre(case.at.0, case.at.1).xy()
        };
        let found = nearest(&g, None, at, case.dir, case.reach);
        match case.found {
            Some((r, c, off)) => {
                let want = if off == Vec2::ZERO {
                    g.centre(r, c).xy()
                } else {
                    at + off
                };
                assert_near(found.unwrap_or_else(|| panic!("{}: none", case.name)), want);
            }
            None => assert_eq!(found, None, "{}", case.name),
        }
    }
    // On open ground the answer is the first probe, a half cell along the way made a unit, though the start is free.
    let g = open_of(40);
    let at = g.centre(20, 20).xy();
    assert_near(
        nearest(&g, None, at, Vec2::new(0.0, -4.0), 3.0).unwrap(),
        at + Vec2::new(0.0, -0.25),
    );
    // The probe refused by the ray: the row at d = 0.25 (n = 1) at k = -1, a metre across.
    let probe = at + Vec2::new(0.25, 0.0);
    let found = nearest(&g, Some(&ByRay::ray(&|p| p.distance(probe) > NEAR)), at, Vec2::X, 3.0);
    assert_near(found.expect("the next candidate"), at + Vec2::new(0.25, 1.0));
    // The ray passing the start alone: GetSafeLocation about it answers it where its cell is free, nothing where not.
    let g = blocked_but(&[(20, 10)]);
    let at = g.centre(20, 10).xy();
    let only_at = |p: Vec2| p.distance(at) < NEAR;
    assert_near(
        nearest(&g, Some(&ByRay::ray(&only_at)), at, Vec2::X, 3.0).expect("at itself"),
        at,
    );
    assert_eq!(
        nearest(&blocked_but(&[]), Some(&ByRay::ray(&only_at)), at, Vec2::X, 3.0),
        None
    );
}

/// Two floors over one grid cell height of 0: the ground asked from above [`Floors::BETWEEN`] is the upper floor's,
/// else the lower's; IsLocationSafe's ray is clear everywhere and each point it is asked at is kept.
struct Floors(std::cell::RefCell<Vec<Vec3>>);

impl Floors {
    /// Fixture: the upper floor's height, and the height between the floors.
    const UPPER: f32 = 6.0;
    const BETWEEN: f32 = 3.0;
}

impl Scene for Floors {
    fn ground_height(&self, at: Vec3) -> f32 {
        if at.z > Self::BETWEEN { Self::UPPER } else { 0.0 }
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        true
    }
    fn location_ray_clear(&self, _: &SafeProbe, at: Vec3) -> bool {
        self.0.borrow_mut().push(at);
        true
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// When NearestFree tries its first probe, the area shall put the probe on the ground asked from the point's own height
/// (not the grid's) and answer it as it stands, so a creature on an upper floor is given a spot on that floor.
/// [NearestFree 0x0073E7F0: `candidate.z = GetGroundHeight(&candidate)` with the candidate the point plus a step of no
/// height, then IsLocationSafe and `*out = candidate`, 0x0073E842-0x0073E8B1; GetGroundHeight 0x0073D520]
#[test]
fn nearest_frees_first_probe_stands_on_the_ground_under_the_points_own_height() {
    let g = open_of(GRID_SIDE);
    let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
    let floors = Floors(Default::default());
    let found = g
        .nearest_free(
            Some(&floors),
            at.extend(Floors::UPPER + 0.2),
            Vec2::X,
            3.0,
            &mover_probe(),
        )
        .expect("the first probe");
    let probe = (at + Vec2::X * (g.cell * 0.5)).extend(Floors::UPPER);
    assert_eq!(found, probe, "on the upper floor, as found");
    assert_eq!(*floors.0.borrow(), [probe], "the ray asked there alone");
}

/// The first `n` jitters FanSearch draws from a stream at 0, as the exe makes them: the seed stepped by `IMUL EAX, EAX,
/// 0x343fd` and `ADD EAX, 0x269ec3` (0x0073E0B2, 0x0073E0B8), its bits 16 to 30 modulo 60 less 45 (0x0073E0C2-0x0073E0EC).
fn fan_jitters(n: usize) -> Vec<f64> {
    /// The multiplier and increment of `g_randomSymmetricSeed`'s generator.
    const MULTIPLIER: u32 = 0x343FD;
    const INCREMENT: u32 = 0x0026_9EC3;
    let mut seed = 0u32;
    (0..n)
        .map(|_| {
            seed = seed.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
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

/// The open fan grid and its middle, its 0.5 m cells a 0.25 m step (`GetGridCellSize` 0x0073DE50 times 0.5).
fn fan_grid() -> (WalkGrid, Vec2) {
    let g = open_of(OPEN_SIDE);
    let start = g.centre(MIDDLE, MIDDLE).xy();
    (g, start)
}

/// When FanSearch runs, the area shall ask its candidates ring by ring a step apart out to the reach, angle by angle,
/// each before its mirror. [FanSearch 0x0073DF70: 0x0073DFAC-0x0073E0A9, 0x0073E1E9, 0x0073E21D, 0x0073E2D6,
/// 0x0073E2F6: the first ring at min(step, reach), trunc(360 step / (8 d)) degrees apart held to 5..120, from 0 to
/// under 180; none with no step]
#[test]
fn the_fans_candidates_are_rings_a_step_apart_each_angle_before_its_mirror() {
    let (g, start) = fan_grid();
    let rings = |reach: f32| {
        let mut ds: Vec<f32> = Vec::new();
        for p in fan_candidates(&g, start, Vec2::X, reach, &mut Randoms::default()) {
            let d = p.distance(start);
            if ds.last().is_none_or(|&l| (l - d).abs() > NEAR) {
                ds.push(d);
            }
        }
        ds
    };
    let close = |a: Vec<f32>, b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < NEAR);
    assert!(close(rings(1.0), &[0.25, 0.5, 0.75, 1.0]), "{:?}", rings(1.0));
    assert!(close(rings(0.3), &[0.25]) && close(rings(0.1), &[0.1]));
    struct Ring {
        name: &'static str,
        reach: f32,
        d: f32,
        candidates: usize,
    }
    #[rustfmt::skip]
    let per_ring = [
        Ring { name: "at the step: 45 degrees", reach: 1.0, d: 0.25, candidates: 7 },
        Ring { name: "0.5 m: 22", reach: 1.0, d: 0.5, candidates: 17 },
        Ring { name: "0.75 m: 15", reach: 1.0, d: 0.75, candidates: 23 },
        Ring { name: "1 m: 11", reach: 1.0, d: 1.0, candidates: 33 },
        Ring { name: "0.05 m: 225 held to 120", reach: 0.05, d: 0.05, candidates: 3 },
        Ring { name: "2.5 m: 4.5 raised to 5", reach: 2.5, d: 2.5, candidates: 70 },
    ];
    for r in per_ring {
        let n = fan_candidates(&g, start, Vec2::X, r.reach, &mut Randoms::default())
            .iter()
            .filter(|p| (p.distance(start) - r.d).abs() < NEAR)
            .count();
        assert_eq!(n, r.candidates, "{}", r.name);
    }
    let j = fan_jitters(1)[0];
    let k = RADIANS_PER_DEGREE;
    let held = fan_candidates(&g, start, Vec2::X, 0.05, &mut Randoms::default());
    assert_near(held[1], fan_point(start, Vec2::X, 0.05, 120.0 * k + j));
    assert_near(held[2], fan_point(start, Vec2::X, 0.05, j - 120.0 * k));
    let all = fan_candidates(&g, start, Vec2::X, 0.25, &mut Randoms::default());
    let order = [
        j,
        j + 45.0 * k,
        j - 45.0 * k,
        j + 90.0 * k,
        j - 90.0 * k,
        j + 135.0 * k,
        j - 135.0 * k,
    ];
    assert_eq!(all.len(), order.len());
    for (p, a) in all.iter().zip(order) {
        assert_near(*p, fan_point(start, Vec2::X, 0.25, a));
    }
    let mut nothing = g.clone();
    nothing.cell = 0.0;
    let mut rng = Randoms::default();
    assert!(
        fan_candidates(&nothing, start, Vec2::X, START_REACH, &mut rng).is_empty() && rng == Randoms::default(),
        "no step"
    );
}

/// When FanSearch starts a ring, the area shall draw one jitter from its own stream and turn the whole ring by that whole
/// number, -45 to 14, taken as radians, the way first made a unit. [FanSearch 0x0073DF70: 0x0073DFF0, 0x0073E0AD-0x0073E0EF,
/// FADD at 0x0073E147; g_randomSymmetricSeed 0x00C36C10; #505]
#[test]
fn each_ring_is_turned_by_its_own_jitter_as_radians() {
    let (g, start) = fan_grid();
    let mut rng = Randoms::default();
    let all = fan_candidates(&g, start, Vec2::X, 1.0, &mut rng);
    let firsts = [0usize, 7, 7 + 17, 7 + 17 + 23];
    for ((&i, d), j) in firsts.iter().zip([0.25f32, 0.5, 0.75, 1.0]).zip(fan_jitters(4)) {
        assert_near(all[i], fan_point(start, Vec2::X, d, j));
    }
    let mut drawn = Randoms::default();
    for _ in 0..4 {
        drawn.symmetric_stream_below(JITTER_SPAN);
    }
    assert_eq!(rng, drawn, "four rings, four draws");
    let j = fan_jitters(1)[0];
    let first = |dir: Vec2| fan_candidates(&g, start, dir, 0.25, &mut Randoms::default())[0];
    assert_near(first(Vec2::new(0.0, 3.0)), fan_point(start, Vec2::Y, 0.25, j));
    assert_near(first(Vec2::ZERO), fan_point(start, Vec2::X, 0.25, j));
    // Over one stream, the first candidate (a = 0, at a reach under the step) always lies a whole radian -45..14 round.
    let g = open_of(40);
    let centre = g.centre(20, 20).xy();
    let mut rng = Randoms::default();
    let mut seen = (f32::MAX, f32::MIN);
    for i in 0..400 {
        let start = centre + Vec2::new(i as f32 * 0.003, (i % 7) as f32 * 0.011);
        let p = fan_search(&g, start, Vec2::X, 0.1, Mover::default(), &mut rng).expect("free ground");
        assert!((p.distance(start) - 0.1).abs() < NEAR);
        let angle = (p - start).y.atan2((p - start).x);
        let off = (-45..=14)
            .map(|j| (angle - j as f32).rem_euclid(std::f32::consts::TAU))
            .map(|o| o.min(std::f32::consts::TAU - o))
            .fold(f32::MAX, f32::min);
        assert!(off < 1e-3, "{angle} is no whole number of radians from -45 to 14");
        seen = (seen.0.min(angle), seen.1.max(angle));
    }
    assert!(seen.0 < -2.0 && seen.1 > 2.0, "whole radians land all round: {seen:?}");
}

/// When FanSearch weighs a candidate, the area shall take the first that IsLocationSafe's ray and then the segment from
/// the start both pass, asking the segment only of a safe one, and stop there. [FanSearch 0x0073DF70: 0x0073E1B4,
/// 0x0073E1DC, 0x0073E312]
#[test]
fn the_fan_takes_the_first_candidate_both_tests_pass() {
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
    // A wall 0.01 m past the start: refused by the segment, or by the ray, the spot is on the near side.
    let wall = start.x + 0.01;
    let open = g.fan_search_with(
        start,
        Vec2::X,
        START_REACH,
        Mover::default(),
        &mut Randoms::default(),
        &|_| true,
        &|_| true,
    );
    assert!(
        open.expect("free ground").x > start.x,
        "toward the goal when nothing is in the way"
    );
    let segment = g.fan_search_with(
        start,
        Vec2::X,
        START_REACH,
        Mover::default(),
        &mut Randoms::default(),
        &|_| true,
        &|p| p.x <= wall,
    );
    assert!(segment.expect("the near side").x <= wall);
    let ray = g.fan_search_with(
        start,
        Vec2::X,
        START_REACH,
        Mover::default(),
        &mut Randoms::default(),
        &|p| p.x <= wall,
        &|_| true,
    );
    assert!(ray.expect("the near side").x <= wall);
    // The reach ray decides the same way for the fan as for the rings.
    let at = g.centre(10, 10).xy();
    let mut rng = Randoms::default();
    assert!(
        g.fan_search_with(at, Vec2::X, 1.0, Mover::default(), &mut rng, &|_| true, &|_| true)
            .is_some()
    );
    assert_eq!(
        g.fan_search_with(at, Vec2::X, 1.0, Mover::default(), &mut rng, &|_| true, &|_| false),
        None
    );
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
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        true
    }
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        self.cast.borrow_mut().push((at, probe.half));
        self.clear
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// A probe's radius, the path's +4.
const SAFE_HALF: f32 = 4.0;

/// A 20 by 20 grid with one wall cell in its middle (10, 10), and that cell's middle.
fn walled_once() -> (WalkGrid, Vec2) {
    let mut g = make(vec![0u8; 400], 20);
    g.set_kind(10, 10, 8);
    let wall = g.cell_position(10, 10).xy();
    (g, wall)
}

/// When IsLocationSafe is asked of a point, the area shall answer 1 only if, in this order, the end test, the footprint
/// ray and, with the creature check, the discs all pass. [IsLocationSafe 0x0073DE70: 0x0073DE94-0x0073DF4B: the end
/// test at half the probe's radius (IsFree 0x00A62A90), one ray of the whole radius, none cast where the end test
/// fails; IsSegmentClearOfCreatures 0x0073D780]
#[test]
fn a_location_is_safe_by_the_end_test_then_the_ray_then_the_creatures() {
    let (g, wall) = walled_once();
    let probe = SafeProbe {
        half: SAFE_HALF,
        ..Default::default()
    };
    let rays = Rays::new(true);
    assert!(!g.is_location_safe_in(Some(&rays), wall.extend(0.0), &probe));
    assert!(rays.cast.borrow().is_empty(), "the end test failed: nothing cast");
    let free = Vec3::new(1.0, 1.0, 2.0);
    assert!(g.is_location_safe_in(Some(&rays), free, &probe));
    assert_eq!(
        *rays.cast.borrow(),
        [(free, SAFE_HALF)],
        "one ray, at the point, of the path's radius"
    );
    assert!(
        !g.is_location_safe_in(Some(&Rays::new(false)), free, &probe),
        "a blocked ray"
    );
    assert!(
        g.is_location_safe_in(None, free, &probe),
        "no creature check, no scene: safe"
    );
    // The end test at half the radius: a wall within the half fails, one past the half within the whole does not.
    assert!(!g.is_location_safe_in(
        None,
        (wall + Vec2::new(0.75 * SAFE_HALF / 2.0, 0.0)).extend(0.0),
        &probe
    ));
    assert!(g.is_location_safe_in(None, (wall + Vec2::new(0.75 * SAFE_HALF, 0.0)).extend(0.0), &probe));
    // The creature check: the diagonal (x - s, y - s) to (x + s, y + s) against the discs.
    let at = Vec2::new(1.0, 1.0);
    let with_disc = |centre: Vec2| SafeProbe {
        half: 0.5,
        discs: vec![Disc {
            id: 1,
            centre,
            radius: 0.1,
        }],
        ..Default::default()
    };
    assert!(
        !g.is_location_safe_in(None, at.extend(0.0), &with_disc(at)),
        "a disc on the point"
    );
    assert!(
        !g.is_location_safe_in(None, at.extend(0.0), &with_disc(at + Vec2::new(0.4, 0.4))),
        "on the far end"
    );
    assert!(
        g.is_location_safe_in(None, at.extend(0.0), &with_disc(at + Vec2::new(3.0, -3.0))),
        "well off it"
    );
}

/// When IsLocationSafe is asked of a point far off the walk grid, the area shall answer 1, an off-grid cell's middle being
/// the grid's base corner, as vanilla did at (1000, 1000, 0) and (-500, 143, -14). [IsLocationSafe 0x0073DE70;
/// CircleClear 0x00A46FC0: 0x00A47053; CellKind 0x00A49070; CellPosition 0x00A49B70; #440]
#[test]
fn a_location_far_off_the_grid_is_safe() {
    let g = make(vec![9u8; 100], 10);
    let probe = SafeProbe {
        half: 0.5,
        ..Default::default()
    };
    assert!(
        !g.is_location_safe_in(None, Vec3::new(2.0, 2.0, 0.0), &probe),
        "on the walled grid: unsafe"
    );
    for at in [
        [1000.0, 1000.0, 0.0],
        [-500.0, 143.0, -14.0],
        [3.0, 1000.0, 0.0],
        [-500.0, 2.0, 0.0],
    ] {
        assert!(g.is_location_safe_in(None, Vec3::from_array(at), &probe), "{at:?}");
    }
}

/// A test grid's side and the cell a search is about.
const GRID_SIDE: i32 = 20;
const CENTRE_CELL: i32 = 10;

/// Every point GetSafeLocation asks IsLocationSafe's ray about, in its order, with the answer `ray` gives.
fn safe_asks(g: &WalkGrid, at: Vec2, min: f32, max: f32, ray: &dyn Fn(Vec2) -> bool) -> (Option<Vec2>, Vec<Vec2>) {
    let asked = std::cell::RefCell::new(Vec::new());
    let record = |p: Vec2| {
        asked.borrow_mut().push(p);
        ray(p)
    };
    let ask = SafeLocationAsk {
        min_radius: min,
        max_radius: max,
        reachable: false,
        snap: false,
    };
    let found = found_xy(g.get_safe_location(Some(&ByRay::ray(&record)), at.extend(0.0), ask, &mover_probe()));
    (found, asked.into_inner())
}

/// The ring a point is on about another: their Chebyshev distance.
fn ring_of(p: Vec2, at: Vec2) -> f32 {
    let off = p - at;
    off.x.abs().max(off.y.abs())
}

/// When GetSafeLocation searches about a point, the area shall ask, in this order, the point (at a minimum of 0), then
/// square rings a step apart, bottom and top, then sides. [GetSafeLocation 0x0073E370: 0x0073E3C6-0x0073E3E5,
/// 0x0073E4A8-0x0073E503, 0x0073E512-0x0073E73D: from the minimum, else a half-cell step, while within the maximum, by
/// rising x then rising y]
#[test]
fn the_safe_location_asks_the_point_then_square_rings_in_the_engines_order() {
    let g = open_of(GRID_SIDE);
    let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
    assert_eq!(
        safe_asks(&g, at, 0.0, 5.0, &|_| true),
        (Some(at), vec![at]),
        "the point first, at a minimum of 0"
    );
    let (found, asked) = safe_asks(&g, at, 0.5, 5.0, &|_| true);
    assert!(
        !asked.contains(&at) && ring_of(found.expect("open ground"), at) == 0.5,
        "a minimum skips the point"
    );
    let rings = |min: f32| {
        let mut out: Vec<f32> = Vec::new();
        for p in safe_asks(&g, at, min, 1.0, &|_| false)
            .1
            .into_iter()
            .filter(|&p| p != at)
        {
            let r = ring_of(p, at);
            if out.last().is_none_or(|&l| (l - r).abs() > NEAR) {
                out.push(r);
            }
        }
        out
    };
    let close = |a: Vec<f32>, b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < NEAR);
    assert!(close(rings(0.0), &[0.25, 0.5, 0.75, 1.0]) && close(rings(0.6), &[0.6, 0.85]));
    let (_, asked) = safe_asks(&g, at, 0.5, 0.5, &|_| false);
    let mut want = Vec::new();
    for dx in [-0.5, -0.25, 0.0, 0.25, 0.5] {
        want.extend([at + Vec2::new(dx, -0.5), at + Vec2::new(dx, 0.5)]);
    }
    for dy in [-0.25, 0.0, 0.25] {
        want.extend([at + Vec2::new(-0.5, dy), at + Vec2::new(0.5, dy)]);
    }
    assert_eq!(asked, want);
    let ring = WalkGrid::ring(Vec2::ZERO, 0.5, 0.5);
    let corners = [
        (-0.5, -0.5),
        (-0.5, 0.5),
        (0.0, -0.5),
        (0.0, 0.5),
        (0.5, -0.5),
        (0.5, 0.5),
        (-0.5, 0.0),
        (0.5, 0.0),
    ];
    assert_eq!(
        ring,
        corners.map(|(x, y)| Vec2::new(x, y)).to_vec(),
        "a ring of a half-cell step"
    );
    let mut stepless = open_of(GRID_SIDE);
    stepless.cell = 0.0;
    assert_eq!(
        safe_asks(&stepless, at, 0.0, 5.0, &|_| false),
        (None, vec![at]),
        "no step: the point alone"
    );
}

/// When GetSafeLocation weighs a ring point, the area shall take the first that IsLocationSafe and then, when asked,
/// the reach segment pass, else none. [GetSafeLocation 0x0073E370: 0x0073E58A, 0x0073E59D, 0x0073E5A8, 0x0073E750,
/// 0x0073E75B; IsSegmentClearExceptMover 0x0067CFA0 asked only of a safe one]
#[test]
fn the_safe_location_takes_the_first_ring_point_safe_and_reachable() {
    let g = open_of(GRID_SIDE);
    let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
    let (_, ring) = safe_asks(&g, at, 0.5, 0.5, &|_| false);
    let (asked, reached) = (std::cell::Cell::new(0), std::cell::RefCell::new(Vec::new()));
    let reach = |p: Vec2| {
        reached.borrow_mut().push(p);
        reached.borrow().len() >= 2
    };
    let ray = |_: Vec2| {
        asked.set(asked.get() + 1);
        asked.get() >= 3
    };
    let reachable = |min: f32, max: f32| SafeLocationAsk {
        min_radius: min,
        max_radius: max,
        reachable: true,
        snap: false,
    };
    let scene = ByRay {
        ray: &ray,
        reach: &reach,
    };
    let found = found_xy(g.get_safe_location(Some(&scene), at.extend(0.0), reachable(0.5, 0.5), &mover_probe()));
    assert_eq!(found, Some(ring[3]));
    assert_eq!(asked.get(), 4, "nothing is asked after the winner");
    assert_eq!(
        *reached.borrow(),
        [ring[2], ring[3]],
        "the segment only of the safe ones"
    );
    let wanted = at + Vec2::new(0.75, 0.0);
    let only = |p: Vec2| p.distance(wanted) < NEAR;
    assert_near(
        safe_asks(&g, at, 0.0, 1.0, &only).0.expect("the one safe point"),
        wanted,
    );
    assert_eq!(safe_asks(&g, at, 0.0, 0.5, &only).0, None);
    let beyond = |p: Vec2| p.x - at.x > 0.9;
    let reached_by = |reach: &dyn Fn(Vec2) -> bool| {
        let scene = ByRay { ray: &always, reach };
        found_xy(g.get_safe_location(Some(&scene), at.extend(0.0), reachable(1.0, 5.0), &mover_probe()))
    };
    assert!(beyond(reached_by(&beyond).expect("reachable ground")));
    assert_eq!(reached_by(&|_| false), None);
    // Over a walled box 1.25 m about the point the first free ring point is over 1 m out, on the low-y side.
    let mut g = open_of(GRID_SIDE);
    for r in 8..=12 {
        for c in 8..=12 {
            g.set_kind(r, c, 8);
        }
    }
    let m = Mover::default();
    let found = safe_asks(&g, at, 0.0, 5.0, &|_| true)
        .0
        .expect("free ground past the box");
    assert!(g.is_free(found, m.stamp_radius()) && found.y <= at.y && ring_of(found, at) > 1.0);
    assert_eq!(safe_asks(&g, at, 0.0, 1.0, &|_| true).0, None);
    let p = safe_asks(&open_of(GRID_SIDE), at, 1.0, 5.0, &|_| true).0.unwrap();
    assert_eq!(ring_of(p, at), 1.0, "a minimum skips the rings under it");
}

/// When a safe location is asked near a point, the area shall immediately answer the point when it is safe, else the
/// first safe point of the square rings about it in half-cell steps, on the ground. [CCArea::GetSafeLocation 0x0073E370;
/// IsLocationSafe 0x0073DE70]
#[test]
fn a_safe_location_is_the_point_or_the_first_safe_ring_point_on_the_ground() {
    let probe = SafeProbe {
        half: 0.5,
        ..SafeProbe::default()
    };
    let ask = |max_radius: f32, reachable: bool, snap: bool| SafeLocationAsk {
        min_radius: 0.0,
        max_radius,
        reachable,
        snap,
    };
    let ground = Ground::flat(3.0);
    let mut g = make(vec![0u8; 400], 20);
    let at = centre(&g, 10, 10);
    let given = at.extend(7.0);
    assert_eq!(
        g.get_safe_location(Some(&ground), given, ask(20.0, false, true), &probe),
        SafeSearch::Found(at.extend(3.0)),
        "a safe point, snapped"
    );
    assert_eq!(
        g.get_safe_location(Some(&ground), given, ask(20.0, false, false), &probe),
        SafeSearch::Found(given),
        "a safe point keeps its z unsnapped"
    );
    g.set_kind(10, 10, WALL);
    assert_eq!(
        g.get_safe_location(Some(&ground), given, ask(20.0, false, true), &probe),
        SafeSearch::Found((at + Vec2::new(-0.5, -0.5)).extend(3.0)),
        "the second ring's first corner, the first safe point"
    );
    let touching = Ground {
        sphere_clear: false,
        ..Ground::flat(3.0)
    };
    assert_eq!(
        g.get_safe_location(Some(&touching), given, ask(20.0, true, true), &probe),
        SafeSearch::Stopped(at.extend(3.0)),
        "a sphere in a shape stops the search"
    );
    assert_eq!(
        g.get_safe_location(Some(&ground), given, ask(0.25, false, true), &probe),
        SafeSearch::Nothing,
        "nothing safe within reach"
    );
    assert_eq!(
        g.get_safe_location(Some(&ground), given, ask(20.0, true, true), &probe),
        SafeSearch::Found((at + Vec2::new(-0.5, -0.5)).extend(3.0)),
        "a clear sphere under the reachable flag: the rings, every candidate reached"
    );
    g.cell = 0.0;
    let beyond_the_point = SafeLocationAsk {
        min_radius: 0.5,
        ..ask(20.0, false, true)
    };
    assert_eq!(
        g.get_safe_location(Some(&ground), given, beyond_the_point, &probe),
        SafeSearch::Stopped(at.extend(3.0)),
        "a grid of no cell size stops at the point"
    );
}

/// A level whose physics walk line is clear, keeping the lift and the clearance each cast is given.
struct Climbs(std::cell::RefCell<Vec<(f32, f32)>>);

impl Scene for Climbs {
    fn ground_height(&self, at: Vec3) -> f32 {
        at.z
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, lift: f32, clearance: f32) -> bool {
        self.0.borrow_mut().push((lift, clearance));
        true
    }
    fn location_ray_clear(&self, _: &SafeProbe, _: Vec3) -> bool {
        true
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// When the path request's last fallback casts the physics walk line, the area shall give it the lift 0.5 and the grid's
/// own clearance, whatever its ends. [RequestPath 0x0073EA80: the float at 0x00B1B7B4 pushed at 0x0073EED4;
/// GetGridClearance 0x0067C950: 0x0067C959; Grid::GetClearance 0x00A46830]
#[test]
fn the_walk_line_lifts_half_a_metre_and_climbs_the_grids_clearance_whatever_its_ends() {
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
        let cast = (WALK_SEGMENT_LIFT, clearance);
        assert_eq!(*scene.0.borrow(), [cast, cast]);
    }
}

/// What `walk_segment` asks of its host for one segment: the point GroundHeight is asked at and the cast's two ends;
/// `ground` is GroundHeight's answer (none: its found flag clear), the cast meeting nothing.
fn walk_segment_asks(
    from: [f32; 3],
    to: [f32; 3],
    lift: f32,
    clearance: f32,
    ground: Option<f32>,
) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let (mut asked, mut cast) = (None, None);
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

/// When a walk segment is cast, the area shall ask the ground at the end, then cast from the raised start to the raised
/// end, a climb over the clearance brought down to it. [WalkSegment 0x00685790: 0x006857F4-0x0068590E: the ground asked
/// twice the lift over the end, the end on it (or its own z) plus the lift; the answer the cast's]
#[test]
fn a_walk_segment_casts_from_the_raised_start_to_the_end_on_the_ground_capped_by_the_clearance() {
    struct Case {
        name: &'static str,
        from: [f32; 3],
        to: [f32; 3],
        lift: f32,
        clearance: f32,
        ground: Option<f32>,
        asked: [f32; 3],
        start: [f32; 3],
        end: [f32; 3],
    }
    let l = WALK_SEGMENT_LIFT;
    #[rustfmt::skip]
    let cases = [
        Case { name: "the start raised by the lift", from: [1.0, 2.0, 3.0], to: [9.0, 8.0, 3.0], lift: l, clearance: 1.0, ground: None, asked: [9.0, 8.0, 3.0 + 2.0 * l], start: [1.0, 2.0, 3.0 + l], end: [9.0, 8.0, 3.0 + l] },
        Case { name: "a lift of 0.25", from: [1.0, 2.0, -4.0], to: [9.0, 8.0, 3.0], lift: 0.25, clearance: 1.0, ground: Some(7.0), asked: [9.0, 8.0, 3.5], start: [1.0, 2.0, -3.75], end: [9.0, 8.0, -2.75] },
        Case { name: "the ground asked twice the lift over the end", from: [1.0, 2.0, 3.0], to: [9.0, 8.0, 5.0], lift: 2.0, clearance: 1.0, ground: Some(0.0), asked: [9.0, 8.0, 9.0], start: [1.0, 2.0, 5.0], end: [9.0, 8.0, 2.0] },
        Case { name: "ground below the end", from: [0.0, 0.0, 0.0], to: [9.0, 8.0, 0.0], lift: l, clearance: 1.0, ground: Some(-2.0), asked: [9.0, 8.0, 2.0 * l], start: [0.0, 0.0, l], end: [9.0, 8.0, -2.0 + l] },
        Case { name: "ground above it within the clearance", from: [0.0, 0.0, 0.0], to: [9.0, 8.0, 0.0], lift: l, clearance: 1.0, ground: Some(0.75), asked: [9.0, 8.0, 2.0 * l], start: [0.0, 0.0, l], end: [9.0, 8.0, 0.75 + l] },
        Case { name: "no ground: its own z", from: [0.0, 0.0, 4.0], to: [9.0, 8.0, 4.0], lift: l, clearance: 1.0, ground: None, asked: [9.0, 8.0, 4.0 + 2.0 * l], start: [0.0, 0.0, 4.0 + l], end: [9.0, 8.0, 4.0 + l] },
        Case { name: "capped: start + clearance", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 1.75, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 3.25] },
        Case { name: "clearance 0: level with the start", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 0.0, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 1.5] },
        Case { name: "exactly the clearance over: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 3.0, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 4.5] },
        Case { name: "within the clearance: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 10.0, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 4.5] },
        Case { name: "level: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 0.0, ground: Some(1.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 1.5] },
        Case { name: "below: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 0.0, ground: Some(-3.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, -2.5] },
        Case { name: "below, whatever the clearance", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: -8.0, ground: Some(-3.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, -2.5] },
        Case { name: "no ground, capped the same way", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 5.0], lift: 0.5, clearance: 1.0, ground: None, asked: [9.0, 8.0, 6.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 2.5] },
    ];
    for case in cases {
        let got = walk_segment_asks(case.from, case.to, case.lift, case.clearance, case.ground);
        assert_eq!(got, (case.asked, case.start, case.end), "{}", case.name);
    }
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
    assert_eq!(
        *calls.borrow(),
        ["ground", "cast"],
        "the ground before the cast, once each"
    );
    for clear in [true, false] {
        assert_eq!(
            walk_segment([0.0; 3], [1.0, 0.0, 0.0], l, 1.0, |_| None, |_, _| clear),
            clear
        );
    }
}
