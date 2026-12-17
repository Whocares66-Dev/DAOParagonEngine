//! `CCObject`'s model level of detail: `GetModelLodLevel`, `RestoreLodState` and the levels a cutscene forces.

use crate::world::World;

/// The LOD class a `CCObject` is constructed with (+0x240, 0x00699AB2), and the two it is later given: a member of the
/// party or the non-party followers (0x00637760, 0x00634352), and a former one or one given an appearance (0x0063791A,
/// 0x00631E80, 0x006C1551).
pub const LOD_CLASS_CONSTRUCTED: i32 = 2;
pub const LOD_CLASS_PARTY: i32 = 0;
pub const LOD_CLASS_LEFT: i32 = 1;

pub use paragon_rendering::model_node::{LEVEL_1_UNAVAILABLE, MODEL_LEVELS, NO_MODEL_LEVEL, forced_unavailable_levels};

/// The model level of detail an object with a model is drawn at, as `CCObject::GetModelLodLevel` (0x00695DE0) answers
/// it (the dword at model +0x150, which the band the object was handed chooses): the host writes it from its figures. A
/// component of the object's entity; an object without it has no model, and the exe's answer is [`NO_MODEL_LEVEL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct ModelLevel(pub i32);

impl World {
    /// The model level the object of id `id` is drawn at ([`ModelLevel`]); none for an object with no model and for an
    /// id naming no object.
    pub fn model_level(&self, id: u32) -> Option<&ModelLevel> {
        self.part(id)
    }

    /// The object of id `id` drawn at the model level `level` ([`ModelLevel`]); nothing for an id naming no object.
    pub fn insert_model_level(&mut self, id: u32, level: i32) {
        if let Some(drawn) = self.made_part(id, || ModelLevel(level)) {
            drawn.0 = level;
        }
    }

    /// The object of id `id` left with no model ([`ModelLevel`] taken off it).
    pub fn remove_model_level(&mut self, id: u32) -> Option<ModelLevel> {
        self.remove_part(id)
    }

    /// `CCObject::GetModelLodLevel` (0x00695DE0): the level its model is drawn at (the dword at model +0x150,
    /// [`ModelLevel`]), [`NO_MODEL_LEVEL`] for an object with no model (0x00695DE6).
    pub fn get_model_lod_level(&self, object: u32) -> i32 {
        self.model_level(object).map_or(NO_MODEL_LEVEL, |l| l.0)
    }

    /// `CCObject::RestoreLodState` (0x006952C0), called by `Conversation::ReleaseLookAt` (0x007F2839): the object's
    /// saved mask is restored, both saved fields cleared and the previous
    /// model level handed to slot 0x144 (CALL at 0x006952E0: `CCCreature::SetModelLodLevel` 0x0069F180 for a creature,
    /// which hands it to the model as a band, [`crate::rendering::lod_band::set_band`], as the band pass does). The
    /// model level comes back on the restored levels; an object with no model (no [`ModelLevel`]) takes nothing (the
    /// null model at 0x00695E2B). A kept [`NO_MODEL_LEVEL`] is handed as no band: the model's choice reads it as band
    /// 0's row (`LodManager::LevelOrderRow` 0x00617024), as [`crate::rendering::model_node::lod_of_band`] reads no
    /// band.
    ///
    /// Left: slot 0x144 of an object that is not a creature (`CCObject::SetModelLodLevel` 0x00695E00, a bound
    /// placeable's), which sets its model's level with no AI level to choose. Paragon keeps no band for a placeable
    /// ([`crate::rendering::lod_band::set_band`] stores a creature's only, as in
    /// [`crate::world::objects::scene::active_changed`]) and draws its model at one level, so nothing would read it.
    pub fn restore_lod_state(&mut self, object: u32) {
        let Some(model) = self.model_state_mut(object) else {
            return;
        };
        model.unavailable_levels = std::mem::take(&mut model.saved_unavailable_levels);
        let model_level = std::mem::replace(&mut model.saved_model_level, NO_MODEL_LEVEL);
        if self.model_level(object).is_some() {
            let band = (model_level != NO_MODEL_LEVEL).then_some(model_level);
            crate::rendering::lod_band::set_band(self, object, band);
        }
    }
}

#[cfg(test)]
mod lod_state_tests {
    use super::*;
    use crate::conversation::scene_objects;
    use crate::math::Vec3;
    use crate::rendering::model_node::force_model_level;
    use crate::world::state::object::ObjectType;

    /// `SaveLodState` (0x006952A0) before `ForceModelLevel` (0x007CD160) preserves the creature's pre-cut unavailable
    /// levels across a cutscene, so `RestoreLodState` (0x006952C0) puts the pre-cut levels back and clears the saved
    /// fields instead of leaking the cut's forced levels past release (#467).
    #[test]
    fn save_lod_state_0x006952a0_before_force_restores_pre_cut_levels_on_release() {
        // ForceModelLevel (0x007CD160) leaves only the requested level free in the low four bits.
        for (cut_lod, mask) in [(-1, 0xf), (0, 0xe), (2, 0xb), (3, 0x7), (5, 0xf)] {
            let mut w = World::default();
            let hero = w.hero();
            let o = w.model_state_mut(hero).unwrap();
            assert_eq!(o.unavailable_levels, 0);
            o.save_lod_state(2);
            o.unavailable_levels = force_model_level(cut_lod).unavailable;
            assert_eq!(
                o.unavailable_levels, mask,
                "cutscene forces actor lod {cut_lod} while bound"
            );
            assert_eq!(o.saved_unavailable_levels, LEVEL_1_UNAVAILABLE);
            assert_eq!(o.saved_model_level, 2);
            w.restore_lod_state(hero);
            let o = w.model_state(hero).unwrap();
            assert_eq!(
                o.unavailable_levels, LEVEL_1_UNAVAILABLE,
                "release restores pre-cut levels for cut lod {cut_lod}"
            );
            assert_eq!(o.saved_unavailable_levels, 0);
            assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
            // After release, band 1 falls back to level 0 (never level 1) and bands 0/2/3 draw their own levels.
            assert_eq!(
                crate::rendering::model_node::lod_of_band_unavailable(Some(1), o.unavailable_levels),
                0
            );
            for band in [0, 2, 3] {
                assert_eq!(
                    crate::rendering::model_node::lod_of_band_unavailable(Some(band), o.unavailable_levels),
                    band as usize
                );
            }
        }
    }

    /// CCObject::GetUnavailableLevels (0x00695240) reads AnimBase::UnavailableLevels
    /// (0x00A5CB10). Level 1 always reads as unavailable, without changing the stored mask.
    #[test]
    fn get_unavailable_levels_0x00695240_preserves_all_other_bits() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.model_state_mut(hero).unwrap();
        for (stored, expected) in [
            (0x0, 0x2),
            (0x1, 0x3),
            (0x4, 0x6),
            (0x8, 0xa),
            (0xd, 0xf),
            (0x2, 0x2),
            (0xf, 0xf),
            (0xe, 0xe),
        ] {
            o.unavailable_levels = stored;
            assert_eq!(o.get_unavailable_levels(), expected, "{stored:#b}");
            assert_eq!(o.unavailable_levels, stored, "{stored:#b}");
        }
    }

    /// `SaveLodState` (0x006952A0) keeps what the function answers and `RestoreLodState` (0x006952C0) sets it back: a
    /// placeable's levels with level 1, as a creature's.
    #[test]
    fn get_unavailable_levels_0x00695240_is_what_save_lod_state_keeps() {
        let mut w = World::default();
        let placeable = w.add(ObjectType::Placeable, "q", "q", w.module(), Vec3::ZERO);
        let o = w.model_state_mut(placeable).unwrap();
        // Forced to level 1, the one level the force leaves free and the answer takes away again.
        o.unavailable_levels = force_model_level(1).unavailable;
        assert_eq!(o.unavailable_levels, 0xd);
        o.save_lod_state(NO_MODEL_LEVEL);
        assert_eq!(o.saved_unavailable_levels, MODEL_LEVELS);
        w.restore_lod_state(placeable);
        let o = w.model_state(placeable).unwrap();
        assert_eq!(o.unavailable_levels, MODEL_LEVELS);
    }

    /// SaveLodState (0x006952A0) snapshots GetUnavailableLevels and GetModelLodLevel
    /// (0x00695DE0) without changing either the stored mask or the drawn level.
    #[test]
    fn save_lod_state_0x006952a0_snapshots_the_mask_and_level() {
        for (level, stored, saved) in [(3, 0, 2), (2, 0b1000, 0b1010), (-1, 0b0101, 0b0111)] {
            let mut w = World::default();
            let hero = w.hero();
            w.insert_model_level(hero, level);
            let drawn = w.get_model_lod_level(hero);
            assert_eq!(drawn, level);
            let o = w.model_state_mut(hero).unwrap();
            o.unavailable_levels = stored;
            o.save_lod_state(drawn);
            assert_eq!((o.saved_unavailable_levels, o.saved_model_level), (saved, level));
            assert_eq!(o.unavailable_levels, stored);
            assert_eq!(w.get_model_lod_level(hero), level);
        }
        let mut w = World::default();
        let placeable = w.add(ObjectType::Placeable, "q", "q", w.module(), Vec3::ZERO);
        let none = w.get_model_lod_level(placeable);
        assert_eq!(none, -1);
        let o = w.model_state_mut(placeable).unwrap();
        o.save_lod_state(2);
        o.save_lod_state(none);
        assert_eq!(o.saved_model_level, -1);
    }

    /// Each save stores both values whole (0x006952AB, 0x006952B8): a second save replaces the first's, nothing
    /// combined.
    #[test]
    fn save_lod_state_0x006952a0_a_second_save_replaces_the_first() {
        let mut w = World::default();
        let hero = w.hero();
        w.model_state_mut(hero).unwrap().unavailable_levels = 0b1001;
        let o = w.model_state_mut(hero).unwrap();
        o.save_lod_state(3);
        o.unavailable_levels = 0b0100;
        o.save_lod_state(0);
        assert_eq!(o.saved_unavailable_levels, 0b0110);
        assert_eq!(o.saved_model_level, 0);
    }

    /// Fixture: a living creature with a model drawn at `level`, in combat so its AI level reads its band (0x007C49B0).
    fn modelled_creature(w: &mut World, level: i32) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.insert_model_level(c, level);
        w.creature_data_mut(c)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        c
    }

    /// RestoreLodState (0x006952C0) restores the mask, hands the level to the creature
    /// (0x0069F180) and clears both saved values. A changed level refreshes combat AI
    /// immediately (0x007C49B0 gives bands 0, 2 and 3 bonuses of 2, 1 and 0).
    #[test]
    fn restore_lod_state_0x006952c0_restores_levels_and_updates_combat_ai() {
        for (kept, stored, restored, interim, ai_before, ai_after) in [
            (0, 0, 2, 3, 2, 4),
            (2, 0, 2, 3, 2, 3),
            (3, 0, 2, 0, 4, 2),
            (0, 0b0100, 0b0110, 3, 2, 4),
            (2, 0b1000, 0b1010, 3, 2, 3),
        ] {
            let mut w = World::default();
            let c = modelled_creature(&mut w, kept);
            let level = w.get_model_lod_level(c);
            let o = w.model_state_mut(c).unwrap();
            o.unavailable_levels = stored;
            o.save_lod_state(level);
            o.unavailable_levels = MODEL_LEVELS;
            crate::rendering::lod_band::set_band(&mut w, c, Some(interim));
            assert_eq!(crate::ai::ai_level::ai_level(&w, c), ai_before);
            w.restore_lod_state(c);
            let o = w.model_state(c).unwrap();
            assert_eq!(o.unavailable_levels, restored);
            assert_eq!((o.saved_unavailable_levels, o.saved_model_level), (0, -1));
            assert_eq!(crate::rendering::lod_band::band(&w, c), Some(kept));
            assert_eq!(crate::ai::ai_level::ai_level(&w, c), ai_after);
        }
    }

    /// The levels are set (0x006952CA) before the band is handed over (0x006952E0): the level the model draws is chosen
    /// with the restored levels (0x00A5D5D5), not the conversation's.
    #[test]
    fn restore_lod_state_0x006952c0_the_band_is_chosen_with_the_restored_levels() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        let o = w.model_state_mut(c).unwrap();
        o.unavailable_levels = force_model_level(2).unavailable;
        o.save_lod_state(0);
        // Held at level 3 alone during the conversation.
        o.unavailable_levels = force_model_level(3).unavailable;
        w.restore_lod_state(c);
        let o = w.model_state(c).unwrap();
        let drawn = crate::rendering::model_node::lod_of_band_unavailable(
            crate::rendering::lod_band::band(&w, c),
            o.unavailable_levels,
        );
        assert_eq!(drawn, 2);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(2));
    }

    /// An object with no model takes no level (the null model at 0x00695E2B, so no `UpdateAILevel`, 0x0069F1AE): the
    /// band and the AI level it has stay, and its keeping is cleared all the same.
    #[test]
    fn restore_lod_state_0x006952c0_a_creature_with_no_model_takes_no_band() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.creature_data_mut(c)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        let ai = crate::ai::ai_level::ai_level(&w, c);
        w.model_state_mut(c).unwrap().save_lod_state(0);
        w.restore_lod_state(c);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(3));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), ai);
        assert_eq!(w.model_state(c).unwrap().saved_model_level, NO_MODEL_LEVEL);
        assert_eq!(w.model_state(c).unwrap().saved_unavailable_levels, 0);
    }

    /// A kept -1 (+0x428 as constructed, 0x006999A5) is handed to slot 0x144 as the band -1, which the model's choice
    /// reads as band 0's row (`LevelOrderRow` 0x00617024, in `LodLevelFromBand` 0x00A5D5D0): with the restored levels
    /// leaving level 0 free, the creature draws level 0 and its AI level is chosen on it (base 2, +2).
    #[test]
    fn restore_lod_state_0x006952c0_a_kept_minus_1_draws_band_0s_level() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 3);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        assert_eq!(w.model_state(c).unwrap().saved_model_level, NO_MODEL_LEVEL);
        w.restore_lod_state(c);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(0));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 4);
    }

    /// `Conversation::ReleaseLookAt` (0x007F2800) restores at 0x007F2839: the band kept by the bind is the creature's
    /// again.
    #[test]
    fn restore_lod_state_0x006952c0_is_run_by_the_release() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 2);
        let level = w.get_model_lod_level(c);
        w.model_state_mut(c).unwrap().save_lod_state(level);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        scene_objects::release_look_at(&mut crate::scripting::delivery::functions(&mut w).game, c, None);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(2));
    }
}
