//! The light subset a figure is shaded by: which of the layout's occludable lights may light it, and whether its share
//! of the sun is dimmed.
//!
//! A figure's model carries a light-subset index, the index of the walk grid's cell under it (`CCCreature::
//! SetLightSubsetIndex` 0x0069E550, from `OnPositionChanged` 0x006B5EF0 with `Pathfinding::World::GetCellData`
//! 0x00A46870; -1 for no cell); while a cutscene places an actor, the cut gives the actor's model the cell's index
//! where it places it, and only while the cut's light occlusion is on (`Actor::SetModelPlace` 0x007CF450). The light
//! manager reads the index back (`LightSubsetOf` 0x004622C0, [`super::manager`]).

/// The light subset a cut actor's model holds, which `LightSubsetOf` (0x004622C0) gives a figure while the manager's
/// switch is on and which only `Actor::SetModelPlace` (0x007CF450) sets for the actor: the walk grid's subset of the
/// cell it places the actor in (`Pathfinding::World::GetCellData` 0x00A46870's last out parameter, -1 where there is no
/// cell, the local at 0x007CF450's start), but only while the cut's `CutsceneLightOcclusion` (the player's +0x28, the
/// byte `SetModelPlace` loads at 0x007CF47A) is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutActorSubset {
    /// The subset index the actor's model holds, None while the cut has set none (the model's own, from where it
    /// stands, applies).
    pub held: Option<i32>,
    /// The cell's subset the actor last placed its model in (`Actor` +0x514), `0xFFFFFFFE` from the constructor
    /// (0x007DFC60).
    cache: i32,
}

/// The value of `Actor` +0x514 the constructor stores (0x007DFC60), different from any cell's subset (-1 or an index).
pub const ACTOR_SUBSET_CACHE_START: i32 = -2;
/// The subset `SetModelPlace` takes where `GetCellData` finds no cell (its local at ESP + 0x18, stored as -1 at
/// 0x007CF48B).
pub const NO_CELL_SUBSET: i32 = -1;

impl Default for CutActorSubset {
    fn default() -> Self {
        Self {
            held: None,
            cache: ACTOR_SUBSET_CACHE_START,
        }
    }
}

impl CutActorSubset {
    /// Part of `Actor::SetModelPlace` (0x007CF450), the subset's part, for the cell the new place is in (`cell` None
    /// where `GetCellData` finds none). An actor that drives an area's creature (`mapped`, +0x1C0 not -1: the `CMP` at
    /// 0x007CF4EF) gives it the cell's index whenever the cut's light occlusion is on (the test at 0x007CF524, then
    /// `CCCreature::SetLightSubsetIndex` 0x0069E550, which keeps the creature's own index when it is the same). An
    /// actor with a model of its own (the first branch) gives it the index only where the cell was found, differs from
    /// the cache and the occlusion is on (`bVar7` and `cVar4`, the tests at 0x007CF4F6..0x007CF50B and 0x007CF549), and
    /// the cache then takes it (0x007CF5CA).
    ///
    /// The slot behind the index is the model's +0x38 (`AnimBase::SetFlaggedMeshValue` 0x00A61920, `AnimBaseWield`'s
    /// 0x00A67180 for a wielding model), which writes the index into each mesh the model has that is flagged for it
    /// (the mesh's +0x24 bit 0x4000, or any mesh while the model's state bit 16 is set, `AnimBase::SetMeshes28`
    /// 0x00A61500) and answers whether it wrote one. INFERRED: the cut actor's model has a mesh flagged for the subset
    /// (the tests at 0x00A61571 and 0x00A615CC), so the slot answers true and the cache takes the index.
    pub fn set_model_place(&mut self, mapped: bool, occlusion: bool, cell: Option<i32>) {
        let index = cell.unwrap_or(NO_CELL_SUBSET);
        if mapped {
            if occlusion {
                self.held = Some(index);
            }
            return;
        }
        if occlusion && cell.is_some() && index != self.cache {
            self.held = Some(index);
            self.cache = index;
        }
    }
}

/// The subset index a figure carries: the one a cut set on its model (-1, no subset, is none), else the walk grid's
/// under it (`LightSubsetOf` 0x004622C0 reads the model's index, which the creature's place or the cut wrote).
pub fn light_subset_of(held: Option<i32>, under: impl FnOnce() -> Option<usize>) -> Option<usize> {
    match held {
        Some(index) => usize::try_from(index).ok(),
        None => under(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SetModelPlace` (0x007CF450): a creature-driving actor (+0x1C0 not -1) gives its creature the cell's subset
    /// while the cut's light occlusion is on (0x007CF524, `SetLightSubsetIndex` CALL 0x007CF532), each time, with no
    /// cache to stop it.
    #[test]
    fn a_creature_actor_gives_its_creature_the_cells_subset_while_occlusion_is_on() {
        let mut creature = CutActorSubset::default();
        creature.set_model_place(true, true, Some(3));
        assert_eq!(creature.held, Some(3));
        creature.set_model_place(true, true, Some(5));
        assert_eq!(creature.held, Some(5));
        creature.held = None;
        creature.set_model_place(true, true, Some(5));
        assert_eq!(
            creature.held,
            Some(5),
            "the same subset again is set again: the creature's branch keeps no cache"
        );
    }

    /// 0x007CF48B: a creature-driving actor placed where no cell is found gives its creature -1, the local's start,
    /// while occlusion is on.
    #[test]
    fn a_creature_actor_gives_its_creature_none_where_no_cell_is_found() {
        let mut creature = CutActorSubset::default();
        creature.set_model_place(true, true, None);
        assert_eq!(creature.held, Some(NO_CELL_SUBSET));
        let mut placed = CutActorSubset::default();
        placed.set_model_place(true, true, Some(3));
        placed.set_model_place(true, true, None);
        assert_eq!(placed.held, Some(NO_CELL_SUBSET), "a held subset is replaced by -1");
    }

    /// 0x007CF493, 0x007CF529, 0x007CF575, 0x007CF5A7: with the cut's light occlusion off no actor's subset is set, the
    /// creature's or the model's, whatever cell it stands in.
    #[test]
    fn no_actor_sets_a_subset_while_occlusion_is_off() {
        for mapped in [true, false] {
            let mut actor = CutActorSubset::default();
            actor.set_model_place(mapped, false, Some(3));
            actor.set_model_place(mapped, false, None);
            assert_eq!(actor.held, None, "mapped {mapped}");
            actor.set_model_place(mapped, true, Some(3));
            actor.set_model_place(mapped, false, Some(4));
            assert_eq!(
                actor.held,
                Some(3),
                "mapped {mapped}: off keeps what an earlier placement set"
            );
        }
    }

    /// 0x007CF4E6, 0x007CF5CA: an actor with a model of its own gives it a found cell's subset that differs from its
    /// cache, and the cache takes it; the first placement differs from the constructor's -2 (0x007DFC60), even a cell's
    /// -1.
    #[test]
    fn an_actors_own_model_takes_a_found_cells_subset_that_differs_from_its_cache() {
        let mut model = CutActorSubset::default();
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, Some(3));
        model.set_model_place(false, true, Some(4));
        assert_eq!(model.held, Some(4));
        let mut fresh = CutActorSubset::default();
        fresh.set_model_place(false, true, Some(NO_CELL_SUBSET));
        assert_eq!(
            fresh.held,
            Some(NO_CELL_SUBSET),
            "a found cell without a subset differs from the start's -2"
        );
    }

    /// 0x007CF5AE, 0x007CF57C: a model placed again in a cell of its cached subset is not set again; the cache is the
    /// last set one, so a third cell back to the first sets it again.
    #[test]
    fn an_actors_own_model_is_not_given_its_cached_subset_again() {
        let mut model = CutActorSubset::default();
        model.set_model_place(false, true, Some(3));
        model.held = None;
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, None, "the cached subset: not set");
        model.set_model_place(false, true, Some(4));
        model.held = None;
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, Some(3), "the cache moved on to 4");
    }

    /// 0x007CF4DA, 0x007CF4C5: a model's actor placed where no cell is found keeps its subset and its cache.
    #[test]
    fn an_actors_own_model_keeps_its_subset_where_no_cell_is_found() {
        let mut model = CutActorSubset::default();
        model.set_model_place(false, true, None);
        assert_eq!(model.held, None);
        model.set_model_place(false, true, Some(3));
        model.set_model_place(false, true, None);
        assert_eq!(model.held, Some(3), "kept");
        model.held = None;
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, None, "the cache still holds 3");
    }

    /// A subset a cut set on the model (`SetModelPlace` 0x007CF450) is the one it is shaded by, -1 none; with none set
    /// the grid's applies.
    #[test]
    fn a_subset_a_cut_set_replaces_the_one_under_the_figure() {
        /// Fixture: the subset under the figure.
        const UNDER: usize = 5;
        /// Fixture: the subset a cut set.
        const SET: usize = 2;
        assert_eq!(light_subset_of(None, || Some(UNDER)), Some(UNDER));
        assert_eq!(light_subset_of(Some(SET as i32), || Some(UNDER)), Some(SET));
        assert_eq!(light_subset_of(Some(-1), || Some(UNDER)), None);
    }
}
