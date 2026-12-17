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

    /// SetModelPlace 0x007CF450 always writes a mapped creature's subset when occlusion is on.
    /// The actor's own model instead requires a found cell and a change since the last write.
    #[test]
    fn placement_tracks_the_cell_only_when_occlusion_is_enabled() {
        for mapped in [true, false] {
            let mut actor = CutActorSubset::default();
            for (enabled, cell, expected) in [
                (false, Some(3), None),
                (false, None, None),
                (true, None, if mapped { Some(-1) } else { None }),
                (true, Some(-1), Some(-1)),
                (true, Some(3), Some(3)),
                (false, Some(4), Some(3)),
                (true, None, if mapped { Some(-1) } else { Some(3) }),
                (true, Some(4), Some(4)),
                (true, Some(5), Some(5)),
            ] {
                actor.set_model_place(mapped, enabled, cell);
                assert_eq!(
                    actor.held, expected,
                    "mapped {mapped}, enabled {enabled}, cell {cell:?}"
                );
            }
        }
    }

    /// 0x007CF524 and 0x007CF5CA. Clearing the mesh's value between placements reveals whether
    /// the actor writes it again. A missing cell leaves the model's cache intact.
    #[test]
    fn only_the_actors_own_model_skips_a_cached_subset() {
        for (mapped, cell, missing_between, expected) in [
            (true, 5, false, Some(5)),
            (false, 3, false, None),
            (false, 3, true, None),
        ] {
            let mut actor = CutActorSubset::default();
            actor.set_model_place(mapped, true, Some(cell));
            if missing_between {
                actor.set_model_place(mapped, true, None);
                assert_eq!(actor.held, Some(3));
            }
            actor.held = None;
            actor.set_model_place(mapped, true, Some(cell));
            assert_eq!(
                actor.held, expected,
                "mapped {mapped}, missing between {missing_between}"
            );
            actor.set_model_place(mapped, true, Some(4));
            actor.held = None;
            actor.set_model_place(mapped, true, Some(cell));
            assert_eq!(actor.held, Some(cell));
        }
    }

    /// 0x004622C0 reads the model subset. A cut's -1 explicitly suppresses the cell lookup.
    #[test]
    fn a_subset_a_cut_set_replaces_the_one_under_the_figure() {
        assert_eq!(light_subset_of(None, || Some(5)), Some(5));
        assert_eq!(light_subset_of(Some(2), || panic!("cut supplied a subset")), Some(2));
        assert_eq!(
            light_subset_of(Some(-1), || panic!("cut explicitly disabled the subset")),
            None
        );
    }
}
