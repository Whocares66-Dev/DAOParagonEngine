//! Walk grids, placeable patches, and placement in an area.

use super::fixtures::words;
use crate::math::{Vec2, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// The kinds the tables' patches write: a shut state's (locked, closed) and an open one's.
pub(crate) const SHUT_KIND: u8 = 7;
pub(crate) const OPEN_KIND: u8 = 1;

/// The stage's area given an open walk grid, its placeables' patches by state: shut for locked and closed, open for the
/// rest; the placeable made a door (its BaseType byte +0x638) where `door` says, and activated on it. The kind and the
/// counter of the cell under the placeable are read with [`under`].
pub(crate) fn on_grid(w: &mut World, p: u32, door: bool, removed_when_dead: bool) {
    use crate::ai::pathfinding::placeable_patch::WalkPatch;
    let one = |kind: u8| WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: crate::math::Vec2::ZERO,
        padding: 0.25,
        cells: vec![kind],
    };
    let types = crate::world::objects::walk_patch::test_types::OneType {
        patches: vec![
            one(SHUT_KIND),
            one(SHUT_KIND),
            one(OPEN_KIND),
            one(OPEN_KIND),
            one(OPEN_KIND),
        ],
        removed_when_dead,
    };
    if door && let Some(h) = w.placeable_mut(p) {
        h.base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
    }
    let area = w.place(p).unwrap().area;
    let grid = crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 100], 10);
    w.set_walk_grid(area, grid, Arc::new(types));
    w.set_active(p, true);
}

/// The kind and the placeable counter of the walk grid's cell under the placeable.
pub(crate) fn under(w: &World, p: u32) -> (u8, u8) {
    let o = w.place(p).unwrap();
    let g = w.walk_grid_of(p).unwrap();
    let (r, c) = g.point_cell(o.position.xy() + crate::math::Vec2::new(0.25, 0.25));
    (g.kind(r, c), g.placeable_count(r, c))
}

/// The patches of the cover's requirements, by appearance, for state 0 alone: 1 a row of 9 one-metre cells along x,
/// based at (5, 0) with a padding of 0.25; 2 the same as a column; 3 a patch of no rows; 4 one of no columns.
/// Appearance 5 has two one-metre cells starting at the origin without padding.
pub(crate) struct Patches;

impl Data for Patches {
    fn walk_patch(&self, appearance: i32, state: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
        if state != 0 {
            return None;
        }
        let (columns, rows) = match appearance {
            1 => (9, 1),
            2 => (1, 9),
            3 => (9, 0),
            4 => (0, 9),
            5 => (2, 1),
            _ => return None,
        };
        Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
            columns,
            rows,
            cell: 1.0,
            base: if appearance == 5 {
                Vec2::ZERO
            } else {
                Vec2::new(5.0, 0.0)
            },
            padding: if appearance == 5 { 0.0 } else { 0.25 },
            cells: vec![0; (columns * rows).max(0) as usize],
        })
    }
}

/// The install of a model's groups mask and its type removed when dead.
pub(crate) struct Masked {
    pub(crate) mask: Option<u32>,
    pub(crate) removed_when_dead: bool,
}

impl Data for Masked {
    fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
        (column == "RemoveWhenDead").then_some(i32::from(self.removed_when_dead))
    }
    fn placeable_groups_mask(&self, _: i32) -> Option<u32> {
        self.mask
    }
}

/// The walk-grid kinds of the patch requirements: a shut placeable's, an open one's, and the level's own under them
/// before any stamp.
pub(crate) const LEVEL_KIND: u8 = 0;

/// Where the patched placeables stand: over cell (4, 4) of a ten by ten grid of half-metre cells, their patch one cell.
pub(crate) const PATCHED_AT: Vec3 = Vec3::new(2.0, 2.0, 0.0);

/// A placeable type with a shut patch (state 0) and an open one (state 1), removed when dead or not.
pub(crate) fn patched_types(removed_when_dead: bool) -> crate::world::objects::walk_patch::test_types::OneType {
    use crate::ai::pathfinding::placeable_patch::WalkPatch;
    let one = |kind: u8| WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: Vec2::ZERO,
        padding: 0.25,
        cells: vec![kind],
    };
    crate::world::objects::walk_patch::test_types::OneType {
        patches: vec![one(SHUT_KIND), one(OPEN_KIND)],
        removed_when_dead,
    }
}

/// An open ten by ten walk grid of half-metre cells.
pub(crate) fn open_grid() -> crate::ai::pathfinding::grid::WalkGrid {
    crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 100], 10)
}

/// An area with an [`open_grid`] whose placeables are of [`patched_types`]: (world, area).
pub(crate) fn patched_area(removed_when_dead: bool) -> (World, u32) {
    let mut w = World::default();
    let types = patched_types(removed_when_dead);
    let area = crate::world::objects::walk_patch::test_types::area_with_grid(&mut w, open_grid(), types);
    (w, area)
}

/// A living placeable of appearance 1 in `state` at [`PATCHED_AT`], made in no area, a door (its BaseType byte +0x638)
/// where `door` says.
pub(crate) fn unplaced(w: &mut World, state: i32, door: bool) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", OBJECT_INVALID, PATCHED_AT);
    w.model_state_mut(p).unwrap().appearance = 1;
    words(w, p).durability.health = 5;
    if door && let Some(h) = w.placeable_mut(p) {
        h.base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
    }
    w.placeable_mut(p).unwrap().load(state);
    p
}

/// The kind and the placeable counter of `area`'s grid cell under [`PATCHED_AT`].
pub(crate) fn cell_under(w: &World, area: u32) -> (u8, u8) {
    let g = w.walk_grid(area).unwrap();
    let (r, c) = g.point_cell(PATCHED_AT.xy() + Vec2::new(0.25, 0.25));
    (g.kind(r, c), g.placeable_count(r, c))
}

/// The class SetLocation as the script's command passes it (mode 0), to (1, 2, 0) in `area`.
pub(crate) fn place(w: &mut World, p: u32, area: u32) {
    crate::game::commands::script_commands::class_set_location(
        &mut crate::scripting::delivery::functions(w).game,
        p,
        area,
        Vec3::new(1.0, 2.0, 0.0),
        crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
    );
}
