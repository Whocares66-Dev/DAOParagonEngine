//! The level's walk grid for the host. The grid's rules are core's (`paragon_core::ai::pathfinding`: the cells, the
//! searches, the smoothing, the stamps); here is what they need of the host: the level's `.arl` as paragon-assets reads it,
//! made the plain data the rules take ([`read_optional`]: once, where the file is read; a placeable's `.pwk` is paragon-data's),
//! the physics scene's answers ([`SceneOf`]) and the clock the searches' stopwatches read.

use crate::movement::ground::Ground;
use crate::vector::ToGlam;
use paragon_core::ai::pathfinding::grid::Grid;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::ai::pathfinding::map_abstraction::Entrance;
use paragon_core::ai::pathfinding::map_abstraction::GridLevel;
use paragon_core::ai::pathfinding::placement::Scene;
use paragon_core::ai::pathfinding::stopwatch::Clock;
use paragon_core::math::{Vec2, Vec3};
use paragon_core::world::placement::SafeProbe;
use std::sync::OnceLock;
use std::time::Instant;

/// The seconds since the first grid was read: the clock an A* call's stopwatch runs on (real time, as vanilla measures
/// its searches' budget).
fn clock() -> Clock {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    Clock::new(move || start.elapsed().as_secs_f64())
}

/// Reads the walk grid of a level's layout (`<level>.arl`), distinguishing a legitimate gridless cinematic
/// layout (`Ok(None)`, e.g. `den510c`) from a corrupt or unreadable `.arl` (`Err`).
pub fn read_optional(arl: &[u8]) -> paragon_assets::Result<Option<WalkGrid>> {
    Ok(paragon_assets::Grid::parse_optional(arl)?.map(from_assets_grid))
}

/// The grid of a level's layout (`<level>.arl`), read by DAOLib's `navigation::GridOf`.
#[cfg(test)]
pub fn read(arl: &[u8]) -> paragon_assets::Result<WalkGrid> {
    let grid = paragon_assets::Grid::parse(arl)?;
    Ok(from_assets_grid(grid))
}

pub(crate) fn from_assets_grid(grid: paragon_assets::Grid) -> WalkGrid {
    let [x, y, z] = grid.base;
    let levels = grid
        .levels
        .into_iter()
        .map(|level| GridLevel {
            block_cells: level.block_cells,
            columns: level.columns,
            rows: level.rows,
            blocks: level
                .blocks
                .into_iter()
                .map(|block| {
                    block
                        .into_iter()
                        .map(|e| Entrance {
                            column: e.column,
                            row: e.row,
                            edges: e.edges,
                            // DAOLib's -1 for none is the byte 0xFF the exe reads (`NO_PARENT_ENTRANCE`).
                            parent: e.parent as u8,
                        })
                        .collect()
                })
                .collect(),
        })
        .collect();
    WalkGrid::new(Grid {
        columns: grid.columns,
        rows: grid.rows,
        cell_size: grid.cell_size,
        base: Vec2::new(x, y),
        base_z: z,
        cells: grid.cells,
        heights: grid.heights,
        height_unit: grid.height_unit,
        clearance: grid.clearance,
        padding: grid.padding,
        sounds: grid.sounds,
        light_subsets: grid.light_subsets,
        levels,
    })
    .with_clock(clock())
}

/// The physics scene the grid's searches ask ([`Scene`]): the area's one scene (`Res<Ground>`,
/// `World::CurrentScene` 0x00648B30), whatever it holds: on a level with no static physics its placeables' shapes
/// alone, so a point's height is the one asked at and the walk line meets the placeables alone, as the engine's are.
/// A missing scene cannot certify a safe placement (0x0067CFA0), but WalkLine still passes (0x006851D0).
pub struct SceneOf<'a>(pub Option<&'a Ground>);

impl paragon_core::world::placement::PlacementScene for Ground {
    fn ground_height(&self, at: Vec3) -> Option<f32> {
        Some(self.height(at.to_array()))
    }

    fn capsule_overlaps(&self, feet: Vec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        Some(self.overlaps_capsule(feet.to_array(), radius, height, above))
    }

    fn controllers_overlap(
        &self,
        a: paragon_core::world::placement::Placed,
        b: paragon_core::world::placement::Placed,
    ) -> Option<bool> {
        Some(a.controller.overlaps(a.feet, &b.controller, b.feet))
    }

    fn nearest_free(
        &self,
        grid: Option<&WalkGrid>,
        at: Vec3,
        dir: paragon_core::math::Vec2,
        reach: f32,
        probe: &SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        let scene = SceneOf(Some(self));
        grid.map(|grid| grid.nearest_free(Some(&scene), at, dir, reach, probe))
    }

    fn get_safe_location(
        &self,
        grid: Option<&WalkGrid>,
        at: Vec3,
        ask: paragon_core::ai::pathfinding::placement::SafeLocationAsk,
        probe: &SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        let scene = SceneOf(Some(self));
        grid.map(|grid| grid.get_safe_location(Some(&scene), at, ask, probe))
    }
}

impl Scene<SafeProbe> for SceneOf<'_> {
    fn ground_height(&self, at: Vec3) -> f32 {
        self.0.map_or(at.z, |g| g.height(at.to_array()))
    }

    fn segment_clear_except_creatures(&self, from: Vec3, to: Vec3) -> bool {
        self.0
            .is_some_and(|g| g.segment_clear_except_creatures(from.to_array(), to.to_array()))
    }

    fn sphere_clear(&self, centre: Vec3, radius: f32, mask: u32) -> bool {
        self.0.is_none_or(|g| g.sphere_clear(centre.to_array(), radius, mask))
    }

    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        self.0
            .is_none_or(|g| g.walk_line(from.glam(), to.glam(), radius, lift, clearance))
    }

    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        self.0
            .is_some_and(|ground| crate::movement::walk::safe_location::ray_clear(Some(ground), probe, at.to_array()))
    }
}

/// Grids for the host's tests.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT;

    /// A square grid of half-metre cells with the bytes given, flat, its padding half a cell.
    pub(crate) fn test_grid(bytes: Vec<u8>, side: i32) -> WalkGrid {
        let count = (side * side) as usize;
        WalkGrid::new(Grid {
            columns: side,
            rows: side,
            cell_size: 0.5,
            padding: 0.25,
            cells: bytes,
            heights: vec![0; count],
            ..Grid::default()
        })
    }

    #[test]
    fn no_scene_cannot_certify_either_placement_ray() {
        let none = SceneOf(None);
        assert!(!none.location_ray_clear(&SafeProbe::default(), Vec3::ZERO));
        assert!(!none.segment_clear_except_creatures(Vec3::ZERO, Vec3::X));
    }

    /// `CCArea::RaycastAllSegmentWalk` 0x006851D0: with no scene instance or physics scene (0x0068521C, 0x0068522D)
    /// nothing is cast and it answers 1, so a walk line through no collision is clear, wherever it runs.
    #[test]
    fn raycast_all_segment_walk_answers_1_with_no_physics_scene() {
        let none = SceneOf(None);
        assert!(none.walk_line(
            Vec3::new(-5.0, 0.0, 0.0),
            Vec3::new(5.0, 0.0, 0.0),
            0.3,
            WALK_SEGMENT_LIFT,
            0.0
        ));
        assert!(none.walk_line(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 0.0, WALK_SEGMENT_LIFT, 1.0));
    }
}
