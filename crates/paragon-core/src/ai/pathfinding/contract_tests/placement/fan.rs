//! FanSearch candidate order, jitter, and reach.

use super::{NEAR, assert_near};
use crate::ai::pathfinding::contract_support::*;
use crate::ai::pathfinding::request_path::START_REACH;

/// The first four draws from the zero-seeded stream at 0x00C36C10, reduced modulo 60 and shifted by -45.
const INITIAL_JITTERS: [i32; 4] = [-7, -6, 13, -8];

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

/// The point at distance `d` and turn `degrees` from a unit `dir`.
fn fan_point(start: Vec2, dir: Vec2, d: f32, degrees: i32) -> Vec2 {
    let (s, c) = f64::from(degrees).to_radians().sin_cos();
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
    let j = INITIAL_JITTERS[0];
    let held = fan_candidates(&g, start, Vec2::X, 0.05, &mut Randoms::default());
    assert_near(held[1], fan_point(start, Vec2::X, 0.05, j + 120));
    assert_near(held[2], fan_point(start, Vec2::X, 0.05, j - 120));
    let all = fan_candidates(&g, start, Vec2::X, 0.25, &mut Randoms::default());
    let order = [j, j + 45, j - 45, j + 90, j - 90, j + 135, j - 135];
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

/// Improvement over the exe: `CCArea::FanSearch` (0x0073DF70, at 0x0073E147 and 0x0073E21D) adds the jitter drawn in
/// degrees straight to the sweep in radians (#505). Each ring draws once from the vanilla stream and centers on the
/// normalized heading plus the jitter in degrees.
#[test]
fn each_ring_is_turned_by_its_own_jitter_in_degrees() {
    let (g, start) = fan_grid();
    let mut rng = Randoms::default();
    let all = fan_candidates(&g, start, Vec2::X, 1.0, &mut rng);
    let firsts = [0usize, 7, 7 + 17, 7 + 17 + 23];
    for ((i, d), j) in firsts.into_iter().zip([0.25, 0.5, 0.75, 1.0]).zip(INITIAL_JITTERS) {
        assert_near(all[i], fan_point(start, Vec2::X, d, j));
    }
    let mut drawn = Randoms::default();
    for _ in 0..4 {
        drawn.symmetric_stream_below(60);
    }
    assert_eq!(rng, drawn, "four rings, four draws");
    let j = INITIAL_JITTERS[0];
    let first = |dir: Vec2| fan_candidates(&g, start, dir, 0.25, &mut Randoms::default())[0];
    assert_near(first(Vec2::new(0.0, 3.0)), fan_point(start, Vec2::Y, 0.25, j));
    assert_near(first(Vec2::ZERO), fan_point(start, Vec2::X, 0.25, j));
}

#[test]
fn the_fan_tries_both_jitter_limits_and_zero_at_short_reach() {
    let (g, start) = fan_grid();
    let reach = 0.1;
    // Zero-based draw indices for the two endpoints and zero in the default stream.
    for (prior_draws, degrees) in [(32, -45), (82, 14), (97, 0)] {
        let mut rng = Randoms::default();
        for _ in 0..prior_draws {
            rng.symmetric_stream_below(60);
        }
        let first = fan_search(&g, start, Vec2::X, reach, Mover::default(), &mut rng).expect("free ground");
        assert_near(first, fan_point(start, Vec2::X, reach, degrees));
    }
}

/// When FanSearch weighs a candidate, the area shall take the first that IsLocationSafe's ray and then the segment from
/// the start both pass, asking the segment only of a safe one, and stop there. [FanSearch 0x0073DF70: 0x0073E1B4,
/// 0x0073E1DC, 0x0073E312]
#[test]
fn the_fan_takes_the_first_candidate_both_tests_pass() {
    let (g, start) = fan_grid();
    let asked = std::cell::RefCell::new(Vec::new());
    let lined = std::cell::RefCell::new(Vec::new());
    let found = g.fan_search_with(
        start,
        Vec2::X,
        START_REACH,
        Mover::default(),
        &mut Randoms::default(),
        &|p| {
            asked.borrow_mut().push(p);
            asked.borrow().len() >= 3
        },
        &|p| {
            lined.borrow_mut().push(p);
            lined.borrow().len() >= 2
        },
    );
    let all = asked.into_inner();
    assert_eq!(all.len(), 4, "no candidate is asked after the winner");
    assert_eq!(found, Some(all[3]));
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
