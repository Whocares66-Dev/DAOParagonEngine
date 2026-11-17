//! `CCCreature`'s questions of its effects and appearance.

use crate::world::state::object::ObjectType;

/// `CCCreature::IsWithinCameraRange` (0x006A3E80): the object's own test (`CCObject::IsWithinCameraRange`, the camera's, which the
/// host answers as `object_in_range`), then the client's party (`GetParty` 0x006A2CC0 answering 0 returns false, the JZ at
/// 0x006A3E99; a world whose party object is gone), and the party's sight, here the byte +0xB80
/// ([`crate::game::combat::CreatureData::seen_by_party`]).
pub fn within_camera_range(world: &crate::world::World, creature: u32, object_in_range: bool) -> bool {
    object_in_range
        && world.get(world.party()).is_some()
        && world.get(creature).is_some_and(|o| o.creature.seen_by_party)
}

/// Part of `CCCreature::ShouldShowInteractiveEffect`: `CCCreature::ShouldShowInteractiveEffect` (0x006BA840): a dead creature (slot 0x1D0 answers 1) that is interactive (+0x42C) and has
/// something to loot (`HasLootableItems` 0x006A90D0, [`crate::game::combat::body_bag`]) shows the interactive sparkle.
pub fn creature_should_show_interactive_effect(world: &crate::world::World, creature: u32) -> bool {
    let Some(o) = world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return false;
    };
    world.creature_dead(creature)
        && o.state.get("interactive").copied().unwrap_or(1) != 0
        && crate::game::combat::body_bag::has_loot(world, o)
}

/// `CCCreature::HasParalyzeEffect` (0x006B9050): an effect of type 8 (EFFECT_TYPE_PARALYZE) held; the portrait's paralysis mark,
/// kept by `RefreshPoolMemberState` (0x006BBCB0) for a member of the pool.
pub fn has_paralyze_effect(world: &crate::world::World, creature: u32) -> bool {
    holds_effect_of_type(world, creature, 8)
}

/// `CCCreature::HasPoisonEffect` (0x006B90E0): an effect of type 0x401 (1025) held; the portrait's poison mark.
pub fn has_poison_effect(world: &crate::world::World, creature: u32) -> bool {
    holds_effect_of_type(world, creature, 0x401)
}

fn holds_effect_of_type(world: &crate::world::World, creature: u32, kind: i32) -> bool {
    world
        .get(creature)
        .is_some_and(|o| o.effects.valid().any(|e| e.kind == kind))
}

/// `CCCreature::CanBleed` (0x006A3A30): apr_base's `BCanBleed` of the appearance (hash 0x423AD260, 1 where the cell is not read);
/// the decapitation's blood (`OnAnimEventDecapitateVFX` 0x006A5C10) and the second caller 0x006A6327 ask it.
pub fn can_bleed(data: &dyn crate::world::game::Data, appearance: i32) -> bool {
    data.m2da_int(crate::TABLE_APPEARANCE, "BCanBleed", appearance, "")
        .unwrap_or(1)
        != 0
}

/// `CCCreature::GetAppearanceHasTurnAttacks` (0x006A8AA0): apr_base's `HasTurnAttacks` (hash 0xB0EAC96B), which `AttackPrepare`
/// (0x007A6150, at 0x007A62C4) tests before it turns a creature toward a target well off its facing.
/// Its caller is `combat::attack::turn_attack_wanted`.
pub fn appearance_has_turn_attacks(data: &dyn crate::world::game::Data, appearance: i32) -> bool {
    data.m2da_int(crate::TABLE_APPEARANCE, "HasTurnAttacks", appearance, "")
        .unwrap_or(0)
        != 0
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::creature::tests_support::held_item;
    use crate::world::state::object::ObjectType;

    /// apr_base's `HasTurnAttacks` by row: row 10 set (1), row 11 set to another non-zero value (2), row 12 cleared (0), any
    /// other row without the cell.
    struct TurnRows;

    impl crate::world::game::Data for TurnRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::TABLE_APPEARANCE || column != "HasTurnAttacks" {
                return None;
            }
            match row {
                10 => Some(1),
                11 => Some(2),
                12 => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `CCCreature::GetAppearanceHasTurnAttacks` 0x006A8AA0: an appearance row whose `HasTurnAttacks` is set answers true.
    #[test]
    fn get_appearance_has_turn_attacks_0x006a8aa0_a_set_flag_answers_true() {
        assert!(super::appearance_has_turn_attacks(&TurnRows, 10));
        assert!(super::appearance_has_turn_attacks(&TurnRows, 11));
    }

    /// A row whose `HasTurnAttacks` is 0, or that has no such cell, answers false.
    #[test]
    fn get_appearance_has_turn_attacks_0x006a8aa0_a_clear_or_missing_flag_answers_false() {
        assert!(!super::appearance_has_turn_attacks(&TurnRows, 12));
        assert!(!super::appearance_has_turn_attacks(&TurnRows, 99));
    }

    /// The row read is the creature's own appearance (`[+0x7B0]+0x58`, 0x006A8AA6): creatures of different appearances
    /// answer their own rows'.
    #[test]
    fn get_appearance_has_turn_attacks_0x006a8aa0_reads_the_creatures_own_row() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let ogre = world.add(ObjectType::Creature, "ogre", "", area, Vec3::ZERO);
        let man = world.add(ObjectType::Creature, "man", "", area, Vec3::X);
        world.get_mut(ogre).unwrap().appearance = 10;
        world.get_mut(man).unwrap().appearance = 12;
        let has = |c: u32| super::appearance_has_turn_attacks(&TurnRows, world.get(c).unwrap().appearance);
        assert!(has(ogre));
        assert!(!has(man));
    }

    /// A creature holding `effects`.
    fn creature_with_effects(w: &mut World, effects: Vec<crate::game::effects::EffectData>) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().effects = effects.into();
        c
    }

    /// An effect of `kind`, valid, with no creator, ability, id or duration type to speak of.
    fn effect_of(kind: i32) -> crate::game::effects::EffectData {
        crate::game::effects::EffectData {
            kind,
            ..Default::default()
        }
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050): true for a creature holding a valid EFFECT_TYPE_PARALYZE (8, pushed at
    /// 0x006B9089), false for one holding no effect.
    #[test]
    fn has_paralyze_effect_0x006b9050_answers_whether_a_paralysis_is_held() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let held = creature_with_effects(&mut w, vec![effect_of(EFFECT_PARALYZE)]);
        let none = creature_with_effects(&mut w, vec![]);
        assert!(super::has_paralyze_effect(&w, held));
        assert!(!super::has_paralyze_effect(&w, none));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) asks with the creator -1, the ability 0, the id -1 and the duration type 0,
    /// each "any" (0x006B9081-0x006B9087): a paralysis of any creator, ability, id and duration type counts.
    #[test]
    fn has_paralyze_effect_0x006b9050_takes_a_paralysis_of_any_creator_ability_id_or_duration() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let paralysis = crate::game::effects::EffectData {
            kind: EFFECT_PARALYZE,
            creator: 41,
            ability: 300,
            id: 12,
            duration_type: 2,
            ..Default::default()
        };
        let c = creature_with_effects(&mut w, vec![paralysis]);
        assert!(super::has_paralyze_effect(&w, c));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) matches the type 8 alone: effects of other types, the poison (1025) among
    /// them, are not a paralysis.
    #[test]
    fn has_paralyze_effect_0x006b9050_passes_over_other_types() {
        let mut w = World::default();
        let c = creature_with_effects(&mut w, vec![effect_of(1025), effect_of(7), effect_of(1014)]);
        assert!(!super::has_paralyze_effect(&w, c));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) collects through 0x00A64D10, which asks with includeInvalid 0: a paralysis
    /// listed invalid is not held, though a valid one beside it is.
    #[test]
    fn has_paralyze_effect_0x006b9050_passes_over_an_invalid_paralysis() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let mut gone = effect_of(EFFECT_PARALYZE);
        gone.invalid = true;
        let c = creature_with_effects(&mut w, vec![gone.clone()]);
        assert!(!super::has_paralyze_effect(&w, c));
        let both = creature_with_effects(&mut w, vec![gone, effect_of(EFFECT_PARALYZE)]);
        assert!(super::has_paralyze_effect(&w, both));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) answers the count compared as at least 1 (`SETNC` at 0x006B90C1): two
    /// paralyses held are true, not only one.
    #[test]
    fn has_paralyze_effect_0x006b9050_is_true_for_more_than_one_paralysis() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let c = creature_with_effects(&mut w, vec![effect_of(EFFECT_PARALYZE), effect_of(EFFECT_PARALYZE)]);
        assert!(super::has_paralyze_effect(&w, c));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0): true for a creature holding a valid effect of type 0x401 (pushed at
    /// 0x006B9119), false for one holding no effect.
    #[test]
    fn has_poison_effect_0x006b90e0_answers_whether_a_poison_is_held() {
        let mut w = World::default();
        let held = creature_with_effects(&mut w, vec![effect_of(0x401)]);
        let none = creature_with_effects(&mut w, vec![]);
        assert!(super::has_poison_effect(&w, held));
        assert!(!super::has_poison_effect(&w, none));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) asks with the creator -1, the ability 0, the id -1 and the duration type 0,
    /// each "any" (0x006B9111-0x006B9117): a poison of any creator, ability, id and duration type counts.
    #[test]
    fn has_poison_effect_0x006b90e0_takes_a_poison_of_any_creator_ability_id_or_duration() {
        let mut w = World::default();
        let poison = crate::game::effects::EffectData {
            kind: 0x401,
            creator: 41,
            ability: 300,
            id: 12,
            duration_type: 2,
            ..Default::default()
        };
        let c = creature_with_effects(&mut w, vec![poison]);
        assert!(super::has_poison_effect(&w, c));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) matches the type 0x401 alone: other types, the paralysis among them, are not
    /// a poison.
    #[test]
    fn has_poison_effect_0x006b90e0_passes_over_other_types() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let c = creature_with_effects(
            &mut w,
            vec![effect_of(EFFECT_PARALYZE), effect_of(0x400), effect_of(0x402)],
        );
        assert!(!super::has_poison_effect(&w, c));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) collects through 0x00A64D10, which asks with includeInvalid 0: a poison listed
    /// invalid is not held, though a valid one beside it is.
    #[test]
    fn has_poison_effect_0x006b90e0_passes_over_an_invalid_poison() {
        let mut w = World::default();
        let mut gone = effect_of(0x401);
        gone.invalid = true;
        let c = creature_with_effects(&mut w, vec![gone.clone()]);
        assert!(!super::has_poison_effect(&w, c));
        let both = creature_with_effects(&mut w, vec![gone, effect_of(0x401)]);
        assert!(super::has_poison_effect(&w, both));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) answers the count compared as at least 1 (`SETNC` at 0x006B9154): two poisons
    /// held are true.
    #[test]
    fn has_poison_effect_0x006b90e0_is_true_for_more_than_one_poison() {
        let mut w = World::default();
        let c = creature_with_effects(&mut w, vec![effect_of(0x401), effect_of(0x401)]);
        assert!(super::has_poison_effect(&w, c));
    }

    /// A creature, dead and with money to loot, interactive as a creature is by default.
    fn lootable_corpse() -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, true);
        w.set_money(c, 5);
        (w, c)
    }

    /// `ShouldShowInteractiveEffect` (0x006BA840): `HasLootableItems` true, slot 0x1D0 (`IsDead`) 1 and +0x42C set: true.
    #[test]
    fn a_dead_interactive_creature_with_loot_shows_the_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        assert!(super::creature_should_show_interactive_effect(&w, c));
        w.get_mut(c).unwrap().state.insert("interactive", 1);
        assert!(super::creature_should_show_interactive_effect(&w, c));
    }

    /// 0x006BA85B: slot 0x1D0 (`IsDead` 0x006A3660) answering anything but 1 gives false, loot and interactive byte or not.
    #[test]
    fn a_living_creature_shows_no_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        w.set_dead_for_test(c, false);
        assert!(!super::creature_should_show_interactive_effect(&w, c));
    }

    /// 0x006BA864: the interactive byte (+0x42C) clear gives false, dead and with loot as it is.
    #[test]
    fn a_creature_not_interactive_shows_no_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        w.get_mut(c).unwrap().state.insert("interactive", 0);
        assert!(!super::creature_should_show_interactive_effect(&w, c));
    }

    /// 0x006BA84A: `HasLootableItems` (0x006A90D0) false gives false; money alone, a droppable item carried alone or one
    /// worn alone is loot, an item not droppable is none.
    #[test]
    fn only_a_creature_with_loot_shows_the_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        w.set_money(c, 0);
        assert!(
            !super::creature_should_show_interactive_effect(&w, c),
            "nothing to loot"
        );
        let item = held_item(&mut w, c);
        assert!(
            !super::creature_should_show_interactive_effect(&w, c),
            "an item not droppable is no loot"
        );
        w.get_mut(item).unwrap().item.as_mut().unwrap().droppable = true;
        assert!(
            super::creature_should_show_interactive_effect(&w, c),
            "a droppable item carried"
        );
        let o = w.get_mut(c).unwrap();
        o.inventory.retain(|&i| i != item);
        o.equipped.insert(crate::game::items::SLOT_MAIN, item);
        assert!(
            super::creature_should_show_interactive_effect(&w, c),
            "a droppable item worn"
        );
    }

    /// The function is `CCCreature`'s: no other object (nor none) shows the creature's interactive effect.
    #[test]
    fn only_a_creature_shows_the_creatures_interactive_effect() {
        let mut w = World::default();
        let bag = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.set_money(bag, 5);
        assert!(!super::creature_should_show_interactive_effect(&w, bag));
        assert!(!super::creature_should_show_interactive_effect(
            &w,
            crate::scripting::value::OBJECT_INVALID
        ));
    }

    /// apr_base's `BCanBleed` by row, for `CanBleed` (0x006A3A30): row 1 reads 0, row 2 reads 1, row 3 reads 5; other
    /// rows and any other table or column read nothing.
    struct Bleeding;

    impl crate::world::game::Data for Bleeding {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::TABLE_APPEARANCE || column != "BCanBleed" {
                return None;
            }
            match row {
                1 => Some(0),
                2 => Some(1),
                3 => Some(5),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// 0x006A3A6C-0x006A3A73: a `BCanBleed` of 0 means the appearance cannot bleed.
    #[test]
    fn can_bleed_is_false_where_the_cell_is_zero() {
        assert!(!super::can_bleed(&Bleeding, 1));
    }

    /// 0x006A3A73 SETNZ: any non-zero `BCanBleed` means the appearance can bleed, not only 1.
    #[test]
    fn can_bleed_is_true_for_any_non_zero_cell() {
        assert!(super::can_bleed(&Bleeding, 2));
        assert!(super::can_bleed(&Bleeding, 3));
    }

    /// 0x006A3A55: the output starts at 1, so a row the table lacks can bleed.
    #[test]
    fn can_bleed_is_true_where_the_cell_is_not_read() {
        assert!(super::can_bleed(&Bleeding, 9));
    }

    /// 0x006A3A3C, 0x006A3A49: the cell is read from the appearance table (2) at the given appearance's row, so each
    /// appearance gets its own row's answer.
    #[test]
    fn can_bleed_reads_the_appearance_tables_row_of_the_appearance() {
        assert_eq!(crate::TABLE_APPEARANCE, 2);
        assert!(!super::can_bleed(&Bleeding, 1));
        assert!(super::can_bleed(&Bleeding, 2));
    }
}

/// Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
/// name). A refactor that breaks one changes what scripts read or what is drawn.
#[cfg(test)]
mod creature_tests {
    use crate::world::World;
    use crate::world::creature::effect_queries::within_camera_range;
    use crate::world::creature::tests_support::creature;

    /// A creature the party has seen (+0xB80 set), in a world with a party.
    fn seen_creature(w: &mut World) -> u32 {
        let c = creature(w);
        w.get_mut(c).unwrap().creature.seen_by_party = true;
        c
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: `CCObject::IsWithinCameraRange` (0x00694DF0) false returns false
    /// (0x006A3E8A, 0x006A3E8C), the party present and its sight set notwithstanding.
    #[test]
    fn is_within_camera_range_0x006a3e80_is_false_outside_the_object_range() {
        let mut w = World::default();
        let c = seen_creature(&mut w);
        assert!(!within_camera_range(&w, c, false));
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: `GetParty` (0x006A2CC0) answering 0 returns false (JZ at 0x006A3E99),
    /// whatever the camera and the sight byte say.
    #[test]
    fn is_within_camera_range_0x006a3e80_is_false_with_no_party() {
        let mut w = World::default();
        let c = seen_creature(&mut w);
        let party = w.party();
        w.destroy(party);
        assert!(!within_camera_range(&w, c, true));
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: in range with a party, the answer is the byte +0xB80 (0x006A3E9B): clear
    /// gives false.
    #[test]
    fn is_within_camera_range_0x006a3e80_is_false_unseen_by_the_party() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(!w.get(c).unwrap().creature.seen_by_party);
        assert!(!within_camera_range(&w, c, true));
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: in range, a party present and +0xB80 set: true (SETNZ 0x006A3EA3).
    #[test]
    fn is_within_camera_range_0x006a3e80_is_true_in_range_with_a_party_that_saw_it() {
        let mut w = World::default();
        let c = seen_creature(&mut w);
        assert!(within_camera_range(&w, c, true));
    }
}
