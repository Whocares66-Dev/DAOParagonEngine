//! `CCArea`'s placement searches over the walk grid: the grid's height at a point (`GetGridHeightAt` 0x0073DE20),
//! whether a mover may stand at a point (`IsLocationSafe` 0x0073DE70), the nearest free place along a way
//! (`NearestFree` 0x0073E7F0), the fan about a blocked start (`FanSearch` 0x0073DF70), the square rings about a point
//! (`GetSafeLocation` 0x0073E370), and the physics walk line (`WalkSegment` 0x00685790, `GetGridClearance` 0x0067C950).

mod fan;
mod nearest;
mod safe_location;
mod walk_line;

use crate::ai::pathfinding::contract_support::{Mover, SafeProbe, Scene, Vec2, Vec3};
use crate::world::placement::SafeSearch;

/// How near a found point must be to the one a requirement names: the float sums of the cell middles.
const NEAR: f32 = 1e-4;

/// A test grid's side and the cell a search is about.
const GRID_SIDE: i32 = 20;
const CENTRE_CELL: i32 = 10;

fn assert_near(p: Vec2, q: Vec2) {
    assert!(p.distance(q) < NEAR, "{p:?} against {q:?}");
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

impl Scene<SafeProbe> for ByRay<'_> {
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
