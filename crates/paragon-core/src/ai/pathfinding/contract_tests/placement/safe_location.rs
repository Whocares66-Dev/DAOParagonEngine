//! IsLocationSafe and GetSafeLocation checks and ring order.

use super::{ByRay, CENTRE_CELL, GRID_SIDE, NEAR, always, assert_near, found_xy, mover_probe};
use crate::ai::pathfinding::contract_support::*;
use crate::ai::pathfinding::contract_tests::WALL;
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::world::placement::SafeSearch;

/// A scene whose footprint ray answers `clear`, noting each point and probe size it is cast at.
struct Rays {
    clear: bool,
    cast: std::cell::RefCell<Vec<(Vec3, f32)>>,
}

impl Rays {
    fn new(clear: bool) -> Self {
        Self {
            clear,
            cast: Default::default(),
        }
    }
}

impl Scene<SafeProbe> for Rays {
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
    let mut g = open_of(20);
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

/// When IsLocationSafe is asked of a point far off the walk grid, the area shall answer 1, an off-grid cell's middle
/// being the grid's base corner, as vanilla did at (1000, 1000, 0) and (-500, 143, -14). [IsLocationSafe 0x0073DE70;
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
    let mut coarse = open_of(GRID_SIDE);
    coarse.cell = 1.0;
    let (_, ring) = safe_asks(&coarse, at, 0.5, 0.5, &|_| false);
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
        corners.map(|(x, y)| at + Vec2::new(x, y)),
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
    let third = at + Vec2::new(-0.25, -0.5);
    let fourth = at + Vec2::new(-0.25, 0.5);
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
    assert_eq!(found, Some(fourth));
    assert_eq!(asked.get(), 4, "nothing is asked after the winner");
    assert_eq!(*reached.borrow(), [third, fourth], "the segment only of the safe ones");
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
/// first safe point of the square rings about it in half-cell steps, on the ground. [CCArea::GetSafeLocation
/// 0x0073E370; IsLocationSafe 0x0073DE70]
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
    let mut g = open_of(20);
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
