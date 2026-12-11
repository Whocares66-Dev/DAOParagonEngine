//! The level's walk grid for the host. The grid's rules are core's (`paragon_core::ai::pathfinding`: the cells, the
//! searches, the smoothing, the stamps); here is what they need of the host: the level's `.arl` as paragon-assets reads it,
//! made the plain data the rules take ([`read`]: once, where the file is read; a placeable's `.pwk` is paragon-data's),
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
    Ok(read_optional_with_collision(arl)?.map(|(grid, _)| grid))
}

/// Reads the walk grid and embedded static-collision bytes (`EnvStatPhysData`) of a level's layout (`<level>.arl`) in
/// a single parse, distinguishing a legitimate gridless cinematic layout (`Ok(None)`) from a corrupt `.arl` (`Err`).
pub(crate) fn read_optional_with_collision(arl: &[u8]) -> paragon_assets::Result<Option<(WalkGrid, Vec<u8>)>> {
    let Some(mut grid) = paragon_assets::Grid::parse_optional(arl)? else {
        return Ok(None);
    };
    let collision = std::mem::take(&mut grid.collision);
    Ok(Some((from_assets_grid(grid), collision)))
}

/// The grid of a level's layout (`<level>.arl`), read by DAOLib's `navigation::GridOf`.
pub fn read(arl: &[u8]) -> paragon_assets::Result<WalkGrid> {
    let grid = paragon_assets::Grid::parse(arl)?;
    Ok(from_assets_grid(grid))
}

fn from_assets_grid(grid: paragon_assets::Grid) -> WalkGrid {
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

/// The physics scene the grid's searches ask ([`Scene`]): the area's scene where its static physics is in it
/// ([`Ground::walk`]). With none, a point's height is the one asked at, the walk line is clear and no sphere touches
/// anything, as the engine's are with no static physics; the segment ray is cast through the area's scene, its
/// placeables' shapes alone (`crate::movement::ground::current`: every area has its one physics scene,
/// `CCArea::IsSegmentClearExceptMover` 0x0067CFA0 casting through it), and the ray across a candidate's footprint still
/// meets the creatures' controllers.
pub struct SceneOf<'a>(pub Option<&'a Ground>);

impl Scene for SceneOf<'_> {
    fn ground_height(&self, at: Vec3) -> f32 {
        self.0.map_or(at.z, |g| g.height(at.to_array()))
    }

    fn segment_clear_except_creatures(&self, from: Vec3, to: Vec3) -> bool {
        let clear = |g: &Ground| g.segment_clear_except_creatures(from.to_array(), to.to_array());
        match self.0 {
            Some(ground) => clear(ground),
            None => crate::movement::ground::current().is_none_or(|g| clear(&g)),
        }
    }

    fn sphere_clear(&self, centre: Vec3, radius: f32, mask: u32) -> bool {
        self.0.is_none_or(|g| g.sphere_clear(centre.to_array(), radius, mask))
    }

    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        self.0
            .is_none_or(|g| g.walk_line(from.glam(), to.glam(), radius, lift, clearance))
    }

    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        crate::movement::walk::safe_location::ray_clear(self.0, probe, at.to_array())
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
