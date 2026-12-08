//! FanSearch candidate order, jitter, and reach.

use super::{NEAR, assert_near};
use crate::ai::pathfinding::contract_support::*;
use crate::ai::pathfinding::placement::{JITTER_OFFSET, JITTER_SPAN};
use crate::ai::pathfinding::request_path::START_REACH;
use crate::math::angle::RADIANS_PER_DEGREE;

/// The first `n` jitters FanSearch draws from a stream at 0, as the exe makes them: the seed stepped by `IMUL EAX, EAX,
/// 0x343fd` and `ADD EAX, 0x269ec3` (0x0073E0B2, 0x0073E0B8), its bits 16 to 30 modulo 60 less 45
/// (0x0073E0C2-0x0073E0EC).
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
    struct Ring {
        name: &'static str,
        reach: f32,
        d: f32,
        candidates: usize,
    }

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

/// When FanSearch starts a ring, the area shall draw one jitter from its own stream and turn the whole ring by that
/// whole number, -45 to 14, taken as radians, the way first made a unit. [FanSearch 0x0073DF70: 0x0073DFF0,
/// 0x0073E0AD-0x0073E0EF, FADD at 0x0073E147; g_randomSymmetricSeed 0x00C36C10; #505]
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
