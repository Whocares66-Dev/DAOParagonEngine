//! `CCObject`'s model level of detail: `GetModelLodLevel`, `RestoreLodState` and the levels a cutscene forces.

use crate::world::World;
use crate::world::state::object::model_state::ModelState;

/// The LOD class a `CCObject` is constructed with (+0x240, 0x00699AB2), and the two it is later given: a member of the
/// party or the non-party followers (0x00637760, 0x00634352), and a former one or one given an appearance (0x0063791A,
/// 0x00631E80, 0x006C1551).
pub const LOD_CLASS_CONSTRUCTED: i32 = 2;
pub const LOD_CLASS_PARTY: i32 = 0;
pub const LOD_CLASS_LEFT: i32 = 1;

/// The bits of the four model levels in a holder's unavailable levels (`ForceModelLevel` 0x007CD160: `AND 0xF` on the
/// shifted complement).
pub const MODEL_LEVELS: u8 = 0xF;
/// Level 1's bit, which `AnimBase::UnavailableLevels` (0x00A5CB10) always sets in what it answers (`OR EAX, 2`), so the
/// band's choice (0x00A5D5D0) never takes level 1 from a row (band 1 is kept only where no level is free, 0x00A5D606)
/// and `CCObject::GetUnavailableLevels` (0x00695240) answers it set.
pub const LEVEL_1_UNAVAILABLE: u8 = 2;
/// The model level `CCObject::GetModelLodLevel` (0x00695DE0) answers an object with no model (`OR EAX, 0xffffffff` at
/// 0x00695DE6), and the one `CCObject::CCObject` (0x006999A5) and `RestoreLodState` (0x006952EC) leave kept at +0x428.
pub const NO_MODEL_LEVEL: i32 = -1;

/// The unavailable levels `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) gives the actor's model: every level but
/// its CutsceneActorLod (+0x4E8), `~(1 << (lod & 0x1F)) & 0xF`. The shift takes the low five bits of any value, so a
/// lod of -1 or of 4 and up leaves no level free (0xF), and the band's choice then falls back to the band itself
/// (0x00A5D5D0).
pub fn forced_unavailable_levels(lod: i32) -> u8 {
    // The shift count is CL's low five bits, as the x86 SHL masks it (0x007CD16E): `wrapping_shl` masks the same way.
    (!1u32.wrapping_shl(lod as u32) & u32::from(MODEL_LEVELS)) as u8
}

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
    /// kept levels set back and its keeping cleared ([`ModelState::restore_lod_state`]), and between the two the kept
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
        let Some(model_level) = self.model_state_mut(object).map(ModelState::restore_lod_state) else {
            return;
        };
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
    use crate::world::state::object::ObjectType;

    /// `ForceModelLevel` (0x007CD160): every level but the lod unavailable, `~(1 << (lod & 0x1F)) & 0xF`; -1 and 4 and
    /// up leave none free.
    #[test]
    fn force_model_level_0x007cd160_frees_only_the_actors_level() {
        /// Fixture: the cut's usual CutsceneActorLod, and one past the four levels.
        const NO_LOD: i32 = -1;
        /// Fixture: a lod past the four levels.
        const PAST_LEVELS: i32 = 5;
        /// Fixture: the cut's lod 2.
        const LOD_2: i32 = 2;
        /// Fixture: lod 2's mask, every level but 2 (0b1011).
        const LOD_2_MASK: u8 = 0b1011;
        /// Fixture: lod 0's mask, levels 1 to 3 (0b1110).
        const LOD_0_MASK: u8 = 0b1110;
        assert_eq!(forced_unavailable_levels(NO_LOD), MODEL_LEVELS);
        assert_eq!(forced_unavailable_levels(PAST_LEVELS), MODEL_LEVELS);
        assert_eq!(forced_unavailable_levels(0), LOD_0_MASK);
        assert_eq!(forced_unavailable_levels(LOD_2), LOD_2_MASK);
    }

    /// `Actor::Bind` forces the levels (0x007E39C6) before `BindLookAt` saves them (0x007F24C9), so `ReleaseLookAt`'s
    /// restore (0x007F2839) puts back the forced levels, not the ones from before the cut (#467), and clears what it
    /// kept.
    #[test]
    fn save_lod_state_0x006952a0_after_the_force_keeps_the_cuts_levels_past_the_release() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.model_state_mut(hero).unwrap();
        assert_eq!(o.unavailable_levels, 0);
        o.force_model_level(-1);
        o.save_lod_state(NO_MODEL_LEVEL);
        o.restore_lod_state();
        assert_eq!(o.unavailable_levels, MODEL_LEVELS);
        assert_eq!(o.saved_unavailable_levels, 0);
        // A save before any force keeps level 1's bit, as `GetUnavailableLevels` answers it (0x00A5CB10).
        let mut fresh = w.model_state(hero).unwrap().clone();
        fresh.unavailable_levels = 0;
        fresh.save_lod_state(NO_MODEL_LEVEL);
        fresh.restore_lod_state();
        assert_eq!(fresh.unavailable_levels, LEVEL_1_UNAVAILABLE);
    }

    /// `CCObject::GetUnavailableLevels` (0x00695240) answers a model's levels as `AnimBase::UnavailableLevels`
    /// (0x00A5CB10, `OR EAX, 2`) does: level 1 set, so none stored answers level 1 alone and a forced set answers
    /// itself with level 1.
    #[test]
    fn get_unavailable_levels_0x00695240_sets_level_1_on_a_models_levels() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.model_state_mut(hero).unwrap();
        assert_eq!(o.get_unavailable_levels(), LEVEL_1_UNAVAILABLE);
        o.force_model_level(0);
        assert_eq!(
            o.get_unavailable_levels(),
            forced_unavailable_levels(0) | LEVEL_1_UNAVAILABLE
        );
        o.force_model_level(-1);
        assert_eq!(o.get_unavailable_levels(), MODEL_LEVELS);
    }

    /// The model's other bits are passed through as stored (0x00A5CB10 reads +0x15C whole): each level's bit, with
    /// level 1 set or not before, comes back with level 1 added and nothing else changed.
    #[test]
    fn get_unavailable_levels_0x00695240_passes_the_other_levels_through() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.model_state_mut(hero).unwrap();
        for levels in [0b0001, 0b0100, 0b1000, 0b1101, 0b0010, 0b1111] {
            o.unavailable_levels = levels;
            assert_eq!(o.get_unavailable_levels(), levels | LEVEL_1_UNAVAILABLE, "{levels:#b}");
            // A read: the stored levels stay as they were.
            assert_eq!(o.unavailable_levels, levels, "{levels:#b}");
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
        o.force_model_level(1);
        assert_eq!(o.unavailable_levels & LEVEL_1_UNAVAILABLE, 0);
        o.save_lod_state(NO_MODEL_LEVEL);
        assert_eq!(o.saved_unavailable_levels, o.get_unavailable_levels());
        assert_eq!(o.saved_unavailable_levels, MODEL_LEVELS);
        o.restore_lod_state();
        assert_eq!(o.unavailable_levels, MODEL_LEVELS);
    }

    /// `SaveLodState` (0x006952A0) keeps `GetUnavailableLevels`' answer at +0x424 (0x006952AB): the stored levels with
    /// level 1 added, even where level 1 was clear.
    #[test]
    fn save_lod_state_0x006952a0_keeps_the_levels_with_level_1() {
        let mut w = World::default();
        let hero = w.hero();
        w.model_state_mut(hero).unwrap().unavailable_levels = 0b0101;
        let o = w.model_state_mut(hero).unwrap();
        o.save_lod_state(NO_MODEL_LEVEL);
        assert_eq!(o.saved_unavailable_levels, 0b0101 | LEVEL_1_UNAVAILABLE);
    }

    /// `SaveLodState` keeps slot 0x64's answer at +0x428 (0x006952B8): `GetModelLodLevel` (0x00695DE0), the level its
    /// model is drawn at, -1 with no model.
    #[test]
    fn save_lod_state_0x006952a0_keeps_the_model_level() {
        let mut w = World::default();
        let hero = w.hero();
        w.insert_model_level(hero, 3);
        let level = w.get_model_lod_level(hero);
        assert_eq!(level, 3);
        w.model_state_mut(hero).unwrap().save_lod_state(level);
        assert_eq!(w.model_state(hero).unwrap().saved_model_level, 3);

        let placeable = w.add(ObjectType::Placeable, "q", "q", w.module(), Vec3::ZERO);
        let none = w.get_model_lod_level(placeable);
        assert_eq!(none, NO_MODEL_LEVEL);
        w.model_state_mut(placeable).unwrap().save_lod_state(none);
        assert_eq!(w.model_state(placeable).unwrap().saved_model_level, NO_MODEL_LEVEL);
    }

    /// `SaveLodState` writes only +0x424 and +0x428: the model's stored levels and the level it is drawn at are read,
    /// not changed.
    #[test]
    fn save_lod_state_0x006952a0_changes_nothing_it_reads() {
        let mut w = World::default();
        let hero = w.hero();
        w.insert_model_level(hero, 2);
        let level = w.get_model_lod_level(hero);
        w.model_state_mut(hero).unwrap().unavailable_levels = 0b1000;
        let o = w.model_state_mut(hero).unwrap();
        o.save_lod_state(level);
        assert_eq!(o.unavailable_levels, 0b1000);
        assert_eq!(w.model_level(hero), Some(&ModelLevel(2)));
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
        assert_eq!(o.saved_unavailable_levels, 0b0100 | LEVEL_1_UNAVAILABLE);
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

    /// `RestoreLodState` (0x006952C0) puts the levels kept at +0x424 back on the model (`SetUnavailableLevels` at
    /// 0x006952CA), level 1 included as the save kept it.
    #[test]
    fn restore_lod_state_0x006952c0_puts_the_kept_levels_back() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        w.model_state_mut(c).unwrap().unavailable_levels = 0b0100;
        let o = w.model_state_mut(c).unwrap();
        o.save_lod_state(0);
        o.unavailable_levels = MODEL_LEVELS;
        w.restore_lod_state(c);
        assert_eq!(
            w.model_state(c).unwrap().unavailable_levels,
            0b0100 | LEVEL_1_UNAVAILABLE
        );
    }

    /// The kept model level goes to slot 0x144 (0x006952E0, `CCCreature::SetModelLodLevel` 0x0069F180): the creature's
    /// band is that level again, whatever the band pass handed it since.
    #[test]
    fn restore_lod_state_0x006952c0_hands_the_kept_level_back_as_the_band() {
        let mut w = World::default();
        for kept in [0, 2, 3] {
            let c = modelled_creature(&mut w, kept);
            let level = w.get_model_lod_level(c);
            w.model_state_mut(c).unwrap().save_lod_state(level);
            crate::rendering::lod_band::set_band(&mut w, c, Some(if kept == 3 { 0 } else { 3 }));
            w.restore_lod_state(c);
            assert_eq!(crate::rendering::lod_band::band(&w, c), Some(kept), "kept {kept}");
        }
    }

    /// Where the hand-over changed the level, `CCCreature::SetModelLodLevel` runs `UpdateAILevel` at once (0x0069F1BA):
    /// a creature in combat kept at level 0 and since handed band 3 has its AI level chosen anew on band 0
    /// (`AdjustAILevelForBand` 0x007C49B0: base 2, +2 for level 0).
    #[test]
    fn restore_lod_state_0x006952c0_chooses_the_ai_level_anew() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        let level = w.get_model_lod_level(c);
        w.model_state_mut(c).unwrap().save_lod_state(level);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        let far = crate::ai::ai_level::ai_level(&w, c);
        assert_eq!(far, 2);
        w.restore_lod_state(c);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 4);
        assert_eq!(
            crate::ai::ai_level::ai_level(&w, c),
            crate::ai::ai_level::chosen_ai_level(&w, c)
        );
    }

    /// The levels are set (0x006952CA) before the band is handed over (0x006952E0): the level the model draws is chosen
    /// with the restored levels (0x00A5D5D5), not the conversation's.
    #[test]
    fn restore_lod_state_0x006952c0_the_band_is_chosen_with_the_restored_levels() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        let o = w.model_state_mut(c).unwrap();
        o.force_model_level(2);
        o.save_lod_state(0);
        // Held at level 3 alone during the conversation.
        o.force_model_level(3);
        w.restore_lod_state(c);
        let o = w.model_state(c).unwrap();
        let drawn = crate::rendering::model_node::lod_of_band_unavailable(
            crate::rendering::lod_band::band(&w, c),
            o.unavailable_levels,
        );
        assert_eq!(drawn, 2);
    }

    /// After handing over, +0x424 goes to 0 (0x006952E2) and +0x428 to -1 (0x006952EC), the levels and the band it put
    /// back left as they are.
    #[test]
    fn restore_lod_state_0x006952c0_clears_what_it_kept() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 2);
        w.model_state_mut(c).unwrap().unavailable_levels = 0b1000;
        let o = w.model_state_mut(c).unwrap();
        o.save_lod_state(2);
        w.restore_lod_state(c);
        let o = w.model_state(c).unwrap();
        assert_eq!(o.saved_unavailable_levels, 0);
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
        assert_eq!(o.unavailable_levels, 0b1000 | LEVEL_1_UNAVAILABLE);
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

    /// A constructed object keeps -1 at +0x428 (`CCObject::CCObject` 0x006999A5), and `RestoreLodState` (0x006952EC)
    /// puts -1 back after a save.
    #[test]
    fn save_lod_state_0x006952a0_kept_level_is_minus_1_before_and_after() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.model_state_mut(hero).unwrap();
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
        o.save_lod_state(2);
        o.restore_lod_state();
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
    }
}
