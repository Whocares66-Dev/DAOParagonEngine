//! Placeable patches, traps, and use-spot fixtures.

use super::{Data, ObjectType, SafeProbe, UseRing, Vec2, Vec3, WalkGrid, WalkPatch, World};

/// A one-cell patch whose cell lands under the point `at` + (0.25, 0.25) of a 0.5 m grid.
pub(crate) fn one_cell_patch() -> WalkPatch {
    WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: Vec2::ZERO,
        padding: 0.25,
        cells: vec![1],
    }
}

/// Fixture: the placeable's place in the use-spot tests.
pub(crate) const PLACE: Vec2 = Vec2::new(5.0, 5.0);

/// Fixture: a user of PersonalSpace 0.5 and a placeable of no InteractRadius that is no door.
pub(crate) fn plain_ring() -> UseRing {
    UseRing {
        personal_space: 0.5,
        interact: 0.0,
        door: false,
        area_transition: false,
        retry: false,
        circle: crate::world::doors::no_patch_radius(0.5),
    }
}

/// The use spot of a placeable at [`PLACE`] for a user `dz` above it, no scene and an empty probe.
pub(crate) fn spot_of(
    g: &WalkGrid,
    patch: &WalkPatch,
    facing: Vec2,
    user: Vec2,
    dz: f32,
    ring: UseRing,
    sees: &dyn Fn(Vec2) -> bool,
) -> Option<Vec2> {
    g.melee_ring_spot(
        Some(patch),
        PLACE.extend(0.0),
        facing.extend(0.0),
        user.extend(dz),
        ring,
        sees,
        None,
        &SafeProbe::default(),
    )
    .map(Vec3::xy)
}

pub(crate) fn near(a: Option<Vec2>, b: Vec2) -> bool {
    a.is_some_and(|a| (a - b).length() < 1e-4)
}

/// Fixture: where a trap stands, over [`TRAP_CELL`] of the ten by ten grid of half-metre cells.
pub(crate) const TRAP_AT: Vec2 = Vec2::new(2.0, 2.0);
/// Fixture: the grid cell (row, column) a one-cell patch at [`TRAP_AT`] covers.
pub(crate) const TRAP_CELL: (i32, i32) = (4, 4);

/// Fixture: the test grid's row length.
pub(crate) const TRAP_GRID_COLUMNS: i32 = 10;

/// Placeable patches: appearance [`SMALL_PATCH`] a 2 by 2 patch of 1 m cells about the placeable, [`BIG_PATCH`] 20 by
/// 20 (10.5 m each way), [`EMPTY_PATCH`] a patch of no rows; only state 0 has one.
pub(crate) struct Patches;
pub(crate) const SMALL_PATCH: i32 = 1;
pub(crate) const BIG_PATCH: i32 = 2;
pub(crate) const EMPTY_PATCH: i32 = 3;

impl Data for Patches {
    fn walk_patch(&self, appearance: i32, state: i32) -> Option<WalkPatch> {
        if state != 0 {
            return None;
        }
        let side = match appearance {
            SMALL_PATCH => 2,
            BIG_PATCH => 20,
            EMPTY_PATCH => 0,
            _ => return None,
        };
        let half = (side - 1) as f32 * 0.5;
        Some(WalkPatch {
            columns: side,
            rows: side,
            cell: 1.0,
            base: Vec2::new(-half, -half),
            padding: 0.0,
            cells: vec![0; (side * side) as usize],
        })
    }
}

/// A placeable of an appearance put in an area at `at`.
pub(crate) fn placeable_at(w: &mut World, area: u32, appearance: i32, at: Vec3) -> u32 {
    let id = w.add(ObjectType::Placeable, "p", "p", area, at);
    w.model_state_mut(id).unwrap().appearance = appearance;
    id
}
