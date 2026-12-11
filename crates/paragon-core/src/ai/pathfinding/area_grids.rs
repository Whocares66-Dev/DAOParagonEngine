//! The world's walk grids, by area (`Pathfinding::World`'s `AreaGridMap`): the one place a rule finds the grid of the
//! area an object stands in, so a stamp is written inside the call that causes it and the next question in the same
//! step reads it.
//!
//! What happens, in order:
//! 1. An area's layout is read and its grid handed in with the install's placeable types ([`World::set_walk_grid`],
//!    `AreaGridMap::AddAreaGrid` 0x00A48E30). Paragon reads the grid of the area shown alone, so the grid of the area
//!    left goes ([`AreaGrids::insert`], `RemoveAreaGrid` 0x00A48730); the area's placeables then stamp what their own
//!    entries and the areas' restore stamp in the exe ([`World::restore_walk_patches`]).
//! 2. Every rule asks for the grid of an area, or of the area an object is in (`AreaGridMap::Find` 0x00A486A0: the
//!    object's area id, +0x254), at the point it reads or writes it; an area with no grid answers none.
//! 3. A stamp that the other readers of the grid copy (a placeable's patch, a trap's or an area effect's counter, a
//!    grid handed in) moves the revision on ([`AreaGrids::revision`]); a creature's stamp and a search's lift do not.
//!
//! The grids hold no saved state: a load reads the layout again and the objects stamp it again.

use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec3;
use crate::random::Randoms;
use crate::world::World;
use crate::world::objects::walk_patch::PlaceableTypes;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic identity assigned to each [`AreaGrids`] instance so process-wide caches never confuse two worlds at the
/// same numeric revision (e.g. both at revision 1 after a save load or new game).
static NEXT_GRID_INSTANCE: AtomicU64 = AtomicU64::new(1);

/// The clearance `Pathfinding::World::GetClearance` (0x00A46830) answers for an area with no grid, or one of no columns
/// or rows: the `1.0f` it starts its answer with.
pub const NO_GRID_CLEARANCE: f32 = 1.0;

/// The pathfinder's mover (`Pathfinding::Pathfinder` +0xC4, the size, and +0xC0, the stamp class: the one pathfinder
/// the pathfinding world holds), as the last search left it: `CCObject::RequestPath` (0x0073EA80) sets the creature's
/// personal space and ghost flag (daodecomp `CCObjectPath.cpp:63-64`, after its answer-1 return) and
/// `Pathfinding::World::StepPath` (0x00A467A0) the path's radius, the stamp radius, before each search slice. The
/// straight walks asked outside a search (`Pathfinding::World::CanWalkStraight` 0x00A46710, `CanWalkStraightInArea`
/// 0x00A46760) read it, whoever asks ([`World::can_walk_straight`]). The constructor (0x00A4E3A0) clears the class and
/// leaves the size unwritten: 0 here before any search (inferred, #169).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathfinderMover {
    pub size: f32,
    pub class: u8,
}

/// The loaded area's walk grid and what the install says of the placeable types that stamp it.
#[derive(bevy_ecs::resource::Resource)]
pub struct AreaGrids {
    grid: Option<(u32, WalkGrid)>,
    /// The placeable types' patches and removal at death, as the host read them with the grid.
    types: Option<Arc<dyn PlaceableTypes>>,
    /// Process-unique identity of this world's grid map.
    instance_id: u64,
    /// How many times a stamp the grid's copies follow has been written.
    revision: u64,
    /// The pathfinder's mover as the last search left it.
    mover: PathfinderMover,
}

impl Default for AreaGrids {
    fn default() -> Self {
        Self {
            grid: None,
            types: None,
            instance_id: NEXT_GRID_INSTANCE.fetch_add(1, Ordering::Relaxed),
            revision: 0,
            mover: PathfinderMover::default(),
        }
    }
}

impl std::fmt::Debug for AreaGrids {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let areas = self.grid.as_ref().map(|(area, _)| std::slice::from_ref(area));
        f.debug_struct("AreaGrids")
            .field("areas", &areas.unwrap_or_default())
            .field("revision", &self.revision)
            .finish()
    }
}

impl AreaGrids {
    /// The grid of `area`, none where the map holds no grid for it (`AreaGridMap::Find` 0x00A486A0).
    pub fn get(&self, area: u32) -> Option<&WalkGrid> {
        let (loaded, grid) = self.grid.as_ref()?;
        (*loaded == area).then_some(grid)
    }

    /// The grid of `area` to write.
    pub fn get_mut(&mut self, area: u32) -> Option<&mut WalkGrid> {
        let (loaded, grid) = self.grid.as_mut()?;
        (*loaded == area).then_some(grid)
    }

    /// `area`'s grid put in place of every other (`AddAreaGrid` 0x00A48E30; the area left's taken out as
    /// `RemoveAreaGrid` 0x00A48730 does at its unload), with the install's placeable types.
    fn insert(&mut self, area: u32, grid: WalkGrid, types: Arc<dyn PlaceableTypes>) {
        self.grid = Some((area, grid));
        self.types = Some(types);
        self.changed();
    }

    /// The placeable types handed in with the grids.
    pub(crate) fn types(&self) -> Option<&Arc<dyn PlaceableTypes>> {
        self.types.as_ref()
    }

    /// A stamp the grid's copies follow was written.
    pub(crate) fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Process-unique identity of this [`AreaGrids`] instance.
    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// The count of stamps the grid's copies follow: a reader that keeps a copy takes it again when this moves.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// `CCArea::GetGridClearance` (0x0067C950, through `Pathfinding::World::GetClearance` 0x00A46830): the clearance
    /// of `area`'s grid where the map holds one with columns and rows, else [`NO_GRID_CLEARANCE`].
    pub fn clearance(&self, area: u32) -> f32 {
        self.get(area)
            .filter(|g| g.columns > 0 && g.rows > 0)
            .map_or(NO_GRID_CLEARANCE, |g| g.clearance)
    }
}

impl World {
    /// The count of stamps the grids' copies follow ([`AreaGrids::revision`]).
    pub fn walk_grid_revision(&self) -> u64 {
        self.area_grids().revision()
    }

    /// The walk grid of `area`, none where the map holds no grid for it.
    pub fn walk_grid(&self, area: u32) -> Option<&WalkGrid> {
        self.area_grids().get(area)
    }

    /// The walk grid of `area` to write.
    pub fn walk_grid_mut(&mut self, area: u32) -> Option<&mut WalkGrid> {
        self.area_grids_mut().get_mut(area)
    }

    /// The pathfinder's mover as the last search left it ([`PathfinderMover`]).
    pub fn pathfinder_mover(&self) -> PathfinderMover {
        self.area_grids().mover
    }

    /// A search leaves its mover in the pathfinder ([`PathfinderMover`]).
    pub(crate) fn set_pathfinder_mover(&mut self, mover: PathfinderMover) {
        self.area_grids_mut().mover = mover;
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710) and `CanWalkStraightInArea` (0x00A46760): the straight walk
    /// ([`WalkGrid::straight_walk`]) on the grid of `area` (`AreaGridMap::Find` 0x00A486A0; none answers false,
    /// 0x00A46728-0x00A4674E, 0x00A46771-0x00A46799) with the two flags as passed, for the pathfinder's mover as the
    /// last search left it ([`PathfinderMover`]), not the asker's.
    pub fn can_walk_straight(&self, area: u32, from: Vec3, to: Vec3, flag_a: bool, ignore_counter: bool) -> bool {
        let grids = self.area_grids();
        let m = grids.mover;
        grids
            .get(area)
            .is_some_and(|g| g.straight_walk(from, to, m.size, m.class, flag_a, ignore_counter))
    }

    /// `CCArea::GetGridClearance` (0x0067C950, through `Pathfinding::World::GetClearance` 0x00A46830): the clearance of
    /// `area`'s grid (+0x34, [`WalkGrid::clearance`]) where the map holds one with columns and rows, else
    /// [`NO_GRID_CLEARANCE`]: the climb `CCArea::WalkSegment` (0x00685790) allows each segment of a walk line.
    pub fn grid_clearance(&self, area: u32) -> f32 {
        self.area_grids().clearance(area)
    }

    /// The walk grid of the area `object` is in (its area id, +0x254, as `ApplyWalkPatch` 0x0074DBA0 and `RequestPath`
    /// 0x0073EA80 pass it to `AreaGridMap::Find`).
    pub fn walk_grid_of(&self, object: u32) -> Option<&WalkGrid> {
        let area = self.place(object)?.area;
        self.area_grids().get(area)
    }

    /// The walk grid of the area `object` is in, to write.
    pub fn walk_grid_of_mut(&mut self, object: u32) -> Option<&mut WalkGrid> {
        let area = self.place(object)?.area;
        self.area_grids_mut().get_mut(area)
    }

    /// `f` over the walk grid of `object`'s area beside the scripts' random streams, for a search that draws from both
    /// (the away goal's candidates, a path's end repairs). Both resources are borrowed in place.
    pub(crate) fn with_walk_grid_and_random<R>(
        &mut self,
        object: u32,
        f: impl FnOnce(Option<&mut WalkGrid>, &mut Randoms) -> R,
    ) -> R {
        let area = self.place(object).map(|o| o.area);
        let ecs = self.ecs_mut();
        let grids_entity = ecs.resource_entity::<AreaGrids>().expect("AreaGrids resource");
        let random_entity = ecs.resource_entity::<Randoms>().expect("Randoms resource");
        let (grids, random) = if grids_entity == random_entity {
            ecs.entity_mut(grids_entity)
                .into_components_mut::<(&mut AreaGrids, &mut Randoms)>()
                .expect("AreaGrids and Randoms resources")
        } else {
            let [grids, random] = ecs.entity_mut([grids_entity, random_entity]);
            (
                grids.into_mut::<AreaGrids>().expect("AreaGrids resource"),
                random.into_mut::<Randoms>().expect("Randoms resource"),
            )
        };
        let grids = grids.into_inner();
        f(area.and_then(|a| grids.get_mut(a)), random.into_inner())
    }

    /// `area`'s layout read: its grid in place of the area left's, with the install's placeable `types`
    /// (`AreaGridMap::AddAreaGrid` 0x00A48E30). The objects already in the area, placeables and stationary areas of
    /// effect, stamp it as the exe's did into a grid that was there from the area's load on
    /// ([`World::restore_walk_patches`]): a grid read again starts with no stamp.
    pub fn set_walk_grid(&mut self, area: u32, grid: WalkGrid, types: Arc<dyn PlaceableTypes>) {
        self.area_grids_mut().insert(area, grid, types);
        self.restore_walk_patches(area);
        crate::game::combat::aoe::count_areas_of_effect_on_walk_grid(self, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::pathfinding::grid::Grid;
    use crate::ai::pathfinding::placeable_patch::WalkPatch;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// No placeable types: the test's area has no placeables.
    struct NoTypes;

    impl PlaceableTypes for NoTypes {
        fn walk_patches(&self, _: i32) -> Option<Arc<Vec<WalkPatch>>> {
            None
        }

        fn removed_when_dead(&self, _: i32) -> bool {
            false
        }
    }

    /// A search that draws from both is handed the grid of the area its object is in beside the scripts' streams, and
    /// what it draws is drawn from the world's streams: the next draw after the call follows the call's. An object in
    /// an area with no grid is handed none, the streams still.
    #[test]
    fn a_search_has_its_areas_grid_beside_the_streams_and_its_draws_stay_drawn() {
        const CELLS: usize = 4;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let grid = WalkGrid::new(Grid {
            columns: 2,
            rows: 2,
            cell_size: 1.0,
            cells: vec![0; CELLS],
            heights: vec![0; CELLS],
            sounds: vec![0; CELLS],
            ..Grid::default()
        });
        w.set_walk_grid(area, grid, Arc::new(NoTypes));
        let walker = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        let mut expected = *w.random();
        let (first, second, third) = (
            expected.away_goal_below(1000),
            expected.away_goal_below(1000),
            expected.away_goal_below(1000),
        );
        let drawn = w.with_walk_grid_and_random(walker, |grid, random| (grid.is_some(), random.away_goal_below(1000)));
        assert_eq!(
            drawn,
            (true, first),
            "the walker's area's grid, and the streams' next draw"
        );
        let drawn =
            w.with_walk_grid_and_random(elsewhere, |grid, random| (grid.is_some(), random.away_goal_below(1000)));
        assert_eq!(
            drawn,
            (false, second),
            "no grid where the area has none, the streams still"
        );
        assert_eq!(
            w.random_mut().away_goal_below(1000),
            third,
            "the draws in the calls stay drawn"
        );
    }

    /// When a walk line's segment is cast in an area, the area shall give it its grid's clearance as the climb, and 1.0
    /// where it has no grid or one of no columns or rows. [GetGridClearance 0x0067C950 -> World::GetClearance
    /// 0x00A46830: `result = 1.0f`, the grid's +0x34 only where its columns and rows are above 0]
    #[test]
    fn an_areas_clearance_is_its_grids_and_1_with_none() {
        /// Fixture: the clearance the layout writes.
        const CLEARANCE: f32 = 2.5;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        assert_eq!(w.grid_clearance(area), NO_GRID_CLEARANCE, "no grid");
        let grid = |columns| {
            WalkGrid::new(Grid {
                columns,
                rows: 1,
                cell_size: 1.0,
                cells: vec![0; columns as usize],
                heights: vec![0; columns as usize],
                clearance: CLEARANCE,
                ..Grid::default()
            })
        };
        w.set_walk_grid(area, grid(0), Arc::new(NoTypes));
        assert_eq!(w.grid_clearance(area), NO_GRID_CLEARANCE, "a grid of no columns");
        w.set_walk_grid(area, grid(1), Arc::new(NoTypes));
        assert_eq!(w.grid_clearance(area), CLEARANCE);
    }
}
