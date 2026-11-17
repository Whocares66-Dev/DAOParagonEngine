//! `LodManager`: the level-of-detail band a creature's distance puts it in.

use crate::ai::ai_level::update_ai_level;
use crate::game::party::membership::is_creature;
use crate::world::World;

/// The state key of what the model holder stores at +0x150 (lib-agent-2's band reading, dev/PARTY.md): the level of
/// detail the camera-distance band it was handed draws ([`set_band`]). Absent for none (-1), else 0, 2 or 3; 1 only as
/// band 1 kept where no level of its row is free (0x00A5D5D0, 0x00A5D606).
pub(crate) const AI_BAND: &str = "ai_band";

/// The band's thresholds for a game mode (slot 26 of each GameMode, 0x00616FF0): explore, combat, loading and the base
/// mode 10 and 29 m (0x00AE72F8, 0x00B0EB3C), a cutscene 19 and 39 m (0x00B0E6B4, 0x00B0E6B0).
pub(crate) fn band_edges(cutscene: bool) -> (f32, f32) {
    if cutscene { (19.0, 39.0) } else { (10.0, 29.0) }
}

/// The hysteresis of the band's outer edge (0x00618B60): 0.5 m.
pub(crate) const BAND_HYSTERESIS: f32 = 0.5;
/// The band pass runs every 1/3 s (0x00B03C10).
pub const BAND_PERIOD: f32 = 1.0 / 3.0;

/// The band a distance falls in, by the LodManager's bands' edges (each band's edge e and e + 0.5, set per game mode by
/// 0x00616FF0: 10 and 29 m for bands 0 and 2, band 1's 0, a cutscene's 19 and 39) and the band the creature has
/// (read 2026-10-23): beyond band 2's outer edge, 3 at once (0x00618A90); else the first band i whose edge the distance
/// is under (0x00618B60), or whose [e, e + 0.5) it is in, where a creature already in i or i + 1 keeps its band and any
/// other takes i. So 0 to 10.5 m is band 0 coming in and going out (band 1 never kept: no creature has it), and band 3
/// is kept down to 29 m. The band put in may be further out: a full band passes the object on (the cap of 10 objects,
/// `PutInBand` 0x006184E0, [`crate::game::performing::LodManager::put_in_band`]); the band compared with is the model's (object +0x70's slot 25, taken to give the stored band [I]).
pub fn band_of(distance: f32, previous: Option<i32>, cutscene: bool) -> i32 {
    let (near, mid) = band_edges(cutscene);
    if distance > mid + BAND_HYSTERESIS {
        return 3;
    }
    for (i, edge) in [near, 0.0, mid].into_iter().enumerate() {
        let i = i as i32;
        if distance < edge {
            return i;
        }
        if distance < edge + BAND_HYSTERESIS {
            return match previous {
                Some(p) if p == i || p == i + 1 => p,
                _ => i,
            };
        }
    }
    3
}

/// A band handed to a creature (object slot 81, 0x0069F180 -> `CCObject::SetModelLodLevel` 0x00695E00): the model
/// (holder slot 0x60, `GetAnimation` 0x0069A000) is handed the band through its slot 0x44 (`AnimBase::LodLevelFromBand`
/// 0x00A5D5D0, CALL at 0x00695E53), which stores at +0x150 not the band but the level it draws: the first of the band's row
/// of g_modelLodOrder that the object's unavailable levels leave free
/// ([`crate::rendering::model_node::lod_level_from_band`]), and answers whether that level is another than the one held
/// (0x00A5D60A). Only then does the creature run `UpdateAILevel` (0x0069F1AC). So a band whose level is the one held, as
/// any band of a cut actor pinned to one level, changes nothing. None is the band -1 (a kept [`crate::rendering::model_lod_level::NO_MODEL_LEVEL`]
/// handed back by [`World::restore_lod_state`]): band 0's row, and the level -1, none stored, where no level of it is free.
///
/// Left: the band replaced by 0 while `EclipseGame` +0x258 is set (0x00695E0C-0x00695E14). That byte is cleared by the
/// constructor (0x0040DF06) and set only by `EclipseGame::ProcessCommandLineOption` (0x00404B10, at 0x00404E25) in its
/// movie capture option, with the capture's other switches: no player, script or save sets it, and Paragon has no such
/// option. The second argument of slot 0x44, whether the game is not loading (`GameModeController::IsLoading`
/// 0x00640070), goes to the model's reload (`AnimBase::ReloadModel` 0x00A68DB0) alone, which is the host's.
pub fn set_band(world: &mut World, o: u32, band: Option<i32>) {
    if !is_creature(world, o) {
        return;
    }
    let Some(c) = world.get_mut(o) else { return };
    // The level the model takes for the band (CALL 0x00A5CB10 at 0x00A5D5D5, the row walked at 0x00A5D5F0).
    let level = crate::rendering::model_node::lod_level_from_band(band, c.unavailable_levels).map(|l| l as i32);
    if c.state.get(AI_BAND).copied() == level {
        return;
    }
    match level {
        Some(l) => c.state.insert(AI_BAND, l),
        None => c.state.remove(AI_BAND),
    };
    update_ai_level(world, o);
}

/// What a creature's model holds at +0x150: the level of detail the band it was last handed draws ([`set_band`]), which is
/// the band itself while no level but 1 is unavailable.
pub fn band(world: &World, o: u32) -> Option<i32> {
    world.get(o).and_then(|c| c.state.get(AI_BAND).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ai_level::ai_level;
    use crate::ai::ai_level::held_ai_level;
    use crate::game::party::tests_support::OTHER_AREA;
    use crate::game::party::tests_support::banded_creature;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// The model stores the level the band draws, not the band (0x00A5D5F0-0x00A5D61B): the band itself with no level
    /// unavailable, and the one free level of a model pinned to it.
    #[test]
    fn set_model_lod_level_0x00695e00_stores_the_level_the_band_draws() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        for b in [0, 2, 3] {
            set_band(&mut w, c, Some(b));
            assert_eq!(band(&w, c), Some(b));
        }
        let pinned = banded_creature(&mut w);
        w.get_mut(pinned).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
        set_band(&mut w, pinned, Some(0));
        assert_eq!(band(&w, pinned), Some(2));
        // Band 1's row is 1, 0, 2, 3 and level 1 is never free (0x00A5CB10): level 0.
        set_band(&mut w, c, Some(1));
        assert_eq!(band(&w, c), Some(0));
    }

    /// A band whose level is the one held answers 0 (0x00A5D60A), so the creature does not run UpdateAILevel
    /// (0x0069F1AC): an area written behind its back is not seen.
    #[test]
    fn set_model_lod_level_0x00695e00_a_band_of_the_level_held_changes_nothing() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        w.get_mut(c).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 2);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(3));
        assert_eq!(band(&w, c), Some(2));
        assert_eq!(ai_level(&w, c), 2);
        // The same band again, with no level unavailable.
        let free = banded_creature(&mut w);
        set_band(&mut w, free, Some(0));
        w.get_mut(free).unwrap().area = OTHER_AREA;
        set_band(&mut w, free, Some(0));
        assert_eq!(ai_level(&w, free), 3);
    }

    /// A band of another level answers 1 (0x00A5D628) and the creature runs UpdateAILevel at once (0x0069F1BA), whose
    /// bonus is the new level's: also where the band is the same and the levels unavailable are others.
    #[test]
    fn set_model_lod_level_0x00695e00_a_changed_level_runs_update_ai_level() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        set_band(&mut w, c, Some(2));
        assert_eq!(ai_level(&w, c), 2);
        set_band(&mut w, c, Some(3));
        assert_eq!(ai_level(&w, c), 1);
        w.get_mut(c).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(0);
        set_band(&mut w, c, Some(3));
        assert_eq!(band(&w, c), Some(0));
        assert_eq!(ai_level(&w, c), 3);
    }

    /// With every level unavailable the row's loop ends with the band kept (0x00A5D5FE-0x00A5D606): the band is stored.
    #[test]
    fn set_model_lod_level_0x00695e00_no_level_free_stores_the_band() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        w.get_mut(c).unwrap().unavailable_levels = crate::rendering::model_lod_level::MODEL_LEVELS;
        for b in [3, 2, 1, 0] {
            set_band(&mut w, c, Some(b));
            assert_eq!(band(&w, c), Some(b));
        }
    }

    /// No band (-1) is band 0's row (`LodManager::LevelOrderRow` 0x00617024): the model takes band 0's first free level and,
    /// that being another than the one held, the creature runs UpdateAILevel with its bonus (0x00A5D628).
    #[test]
    fn lod_level_from_band_0x00a5d5d0_no_band_stores_band_0s_level() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, None);
        assert_eq!(band(&w, c), Some(0));
        assert_eq!(ai_level(&w, c), 3);
        let pinned = banded_creature(&mut w);
        w.get_mut(pinned).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(3);
        set_band(&mut w, pinned, None);
        assert_eq!(band(&w, pinned), Some(3));
        assert_eq!(ai_level(&w, pinned), 1);
    }

    /// No band with every level unavailable keeps the band -1 as the level (0x00A5D606): another than a level held, so it
    /// is stored and UpdateAILevel runs with no bonus; the same -1 again is the level held and changes nothing (0x00A5D630).
    #[test]
    fn lod_level_from_band_0x00a5d5d0_no_band_with_no_level_free_is_level_minus_1() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        w.get_mut(c).unwrap().unavailable_levels = crate::rendering::model_lod_level::MODEL_LEVELS;
        set_band(&mut w, c, None);
        assert_eq!(band(&w, c), None);
        assert_eq!(ai_level(&w, c), 1);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, None);
        assert_eq!(ai_level(&w, c), 1);
    }

    /// `CCCreature::SetModelLodLevel` (0x0069F180) hands the band to `CCObject::SetModelLodLevel` (CALL 0x00695E00 at
    /// 0x0069F1A5): the creature keeps the level the band's row draws, a pinned model its one free level.
    #[test]
    fn set_model_lod_level_0x0069f180_stores_the_level_the_band_draws() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(3));
        assert_eq!(band(&w, c), Some(3));
        let pinned = banded_creature(&mut w);
        w.get_mut(pinned).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(3);
        set_band(&mut w, pinned, Some(0));
        assert_eq!(band(&w, pinned), Some(3));
    }

    /// 0x0069F1AE-0x0069F1BA: a changed level runs slot 0x154, `UpdateAILevel`, at once: the creature's level is chosen
    /// again with the new band's bonus (band 0 +2, band 2 +1, band 3 none) and anything else that changed since.
    #[test]
    fn set_model_lod_level_0x0069f180_a_changed_level_runs_update_ai_level() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(2));
        assert_eq!(ai_level(&w, c), 2);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        set_band(&mut w, c, Some(3));
        assert_eq!(ai_level(&w, c), 1);
        // The area written behind the engine's back is seen at the next change of level.
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), -1);
    }

    /// The JZ at 0x0069F1AE: the same band again leaves the level held, so no `UpdateAILevel` runs and the creature's level
    /// stays as it was, though its area changed.
    #[test]
    fn set_model_lod_level_0x0069f180_the_level_held_runs_no_update() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(2));
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(2));
        assert_eq!(band(&w, c), Some(2));
        assert_eq!(ai_level(&w, c), 2);
    }

    /// Bands 0 and 1 both draw level 0 (band 1's row is 1, 0, 2, 3 and level 1 is never free): the second is no change of
    /// level, so no `UpdateAILevel` (0x0069F1AE).
    #[test]
    fn set_model_lod_level_0x0069f180_two_bands_of_one_level_are_no_change() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(1));
        assert_eq!(band(&w, c), Some(0));
        assert_eq!(ai_level(&w, c), 3);
    }

    /// Only a creature's slot 0x144 is `CCCreature::SetModelLodLevel`: a placeable handed a band keeps none and its level is
    /// not chosen again here.
    #[test]
    fn set_model_lod_level_0x0069f180_is_a_creatures_only() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let before = held_ai_level(&w, p);
        set_band(&mut w, p, Some(0));
        assert_eq!(band(&w, p), None);
        assert_eq!(held_ai_level(&w, p), before);
    }

    /// `LodManager::SetBandEdge` (0x00616FF0) stores a band's outer edge as its edge plus the double 0.5 (0x00AE70F8, `FADD`
    /// at 0x0061700A): from the edge up to, not at, edge + 0.5 a creature in that band or the next keeps it, and any other
    /// takes the band; at edge + 0.5 the window is over.
    #[test]
    fn set_band_edge_0x00616ff0_puts_the_outer_edge_half_a_metre_out() {
        // Band 2's window, 29 to 29.5 m: band 2 or 3 kept, band 0 taking 2.
        assert_eq!(band_of(29.0, Some(3), false), 3);
        assert_eq!(band_of(29.4, Some(2), false), 2);
        assert_eq!(band_of(29.2, Some(3), false), 3);
        assert_eq!(band_of(29.2, Some(0), false), 2);
        assert_eq!(band_of(28.9, Some(3), false), 2);
        // At the outer edge the window is over.
        assert_eq!(band_of(10.5, Some(0), false), 2);
        assert_eq!(band_of(29.5, Some(2), false), 3);
    }

    /// Band 2's edge outside a cutscene is 29 m (`GameMode::SetLodBandEdges` 0x006942E0, 0x00B0EB3C for band 2), so past its
    /// outer edge, 29.5 m, an object is in band 3 whatever band it had.
    #[test]
    fn set_band_edge_0x00616ff0_band_two_ends_at_29_and_a_half_metres() {
        assert_eq!(band_of(29.4, None, false), 2);
        assert_eq!(band_of(29.5, None, false), 3);
        assert_eq!(band_of(29.6, Some(2), false), 3);
        assert_eq!(band_of(1000.0, None, false), 3);
    }

    /// Band 0's edge outside a cutscene is 10 m (0x00AE72F8, `GameMode::SetLodBandEdges` 0x006942F7): under it band 0, and in
    /// 10 to 10.5 m a creature in band 0 or 1 keeps it and any other takes band 0; at 10.5 m it is past.
    #[test]
    fn set_band_edge_0x00616ff0_band_zero_ends_at_10_metres() {
        assert_eq!(band_of(9.9, None, false), 0);
        assert_eq!(band_of(9.9, Some(2), false), 0);
        assert_eq!(band_of(10.0, None, false), 0);
        assert_eq!(band_of(10.4, Some(0), false), 0);
        assert_eq!(band_of(10.2, Some(2), false), 0);
        assert_eq!(band_of(10.2, Some(1), false), 1);
        assert_eq!(band_of(10.5, None, false), 2);
    }

    /// Band 1's edge is 0 (`FLDZ` at 0x006942FC and 0x00691E92), its outer edge 0.5: no distance is under it, and its window
    /// [0, 0.5) is inside band 0's, which is tested first, so a creature that close is in band 0, a band-1 one too.
    #[test]
    fn set_band_edge_0x00616ff0_band_one_has_the_edge_zero() {
        assert_eq!(band_of(0.0, None, false), 0);
        assert_eq!(band_of(0.2, Some(1), false), 0);
        assert_eq!(band_of(0.2, Some(1), true), 0);
    }

    /// In a cutscene the edges are 19 m and 39 m (`GameModeCutscene::SetLodBandEdges` 0x00691E70: 0x00B0E6B4, 0x00B0E6B0), so
    /// the outer edges are 19.5 m and 39.5 m.
    #[test]
    fn set_band_edge_0x00616ff0_a_cutscenes_edges_are_19_and_39_metres() {
        assert_eq!(band_of(18.0, None, true), 0);
        assert_eq!(band_of(19.2, Some(2), true), 0);
        assert_eq!(band_of(19.5, None, true), 2);
        assert_eq!(band_of(38.0, None, true), 2);
        assert_eq!(band_of(39.2, Some(3), true), 3);
        assert_eq!(band_of(39.4, None, true), 2);
        assert_eq!(band_of(39.5, None, true), 3);
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
    use crate::scripting::commands::names::REMOVE_FROM_PARTY;
    use crate::scripting::commands::names::REMOVE_NON_PARTY_FOLLOWER;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::test_support::creature;

    /// The LOD class (`CCObject` +0x240, what `LodManager::UpdateObjectBand` 0x00618A90 files a distance under) is 2 as constructed
    /// (0x00699AB2), 0 once a non-party follower (`AddNonPartyFollower` 0x00634352) or a party member (`CCParty::Add` 0x00637760), and
    /// 1 once removed from either (`RemoveNonPartyFollower` 0x00631E80, `CCParty::Remove` 0x0063791A).
    #[test]
    fn lod_class_0x00618a90_follows_the_party_and_follower_lists() {
        use crate::rendering::model_lod_level::LOD_CLASS_CONSTRUCTED;
        use crate::rendering::model_lod_level::LOD_CLASS_LEFT;
        use crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        let (mut w, members) = party_of(1, Vec3::new(1.0, 0.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let class = |w: &crate::world::World, o: u32| w.get(o).unwrap().lod_class;
        assert_eq!(class(&w, members[0]), LOD_CLASS_PARTY, "CCParty::Add");
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(members[0])]);
        assert_eq!(class(&w, members[0]), LOD_CLASS_LEFT, "CCParty::Remove");
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(class(&w, dog), LOD_CLASS_CONSTRUCTED);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        assert_eq!(class(&w, dog), LOD_CLASS_PARTY, "AddNonPartyFollower");
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]);
        assert_eq!(class(&w, dog), LOD_CLASS_LEFT, "RemoveNonPartyFollower");
    }
}
