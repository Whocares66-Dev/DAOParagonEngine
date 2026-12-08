//! The creature's own two body overlay slots (`CCCreature::SetBodyOverlayWeightSlot0` 0x006A6D90 and `...Slot1`
//! 0x006A6F60).

/// The blend `SetCombatTrees` (0x006A7F30) asks both slots again with (the float 0x00AE7130): the overlay fades at
/// it, units a second, as the combat trees go on or off.
pub const COMBAT_TREES_BLEND: f32 = 3.0;

/// What `CCCreature::SetBodyOverlayWeightSlot0` (0x006A6D90) reads of the creature.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slot0 {
    /// The appearance's race is human (its type 3) and the gender female (2).
    pub human_female: bool,
    /// The movement controller is in combat speed (`MovementController::combatSpeed`, which `SetCombatTrees` sets):
    /// the slot is 0 throughout.
    pub combat_speed: bool,
    /// The item in the chest slot (inventory slot 4), where there is one.
    pub chest: Option<ChestItem>,
    /// `CRules::GetGlobalFloat(0x13, 0x3fc13de1, 0.1)`.
    pub global_13: f32,
}

/// The chest slot's item as slot 0 reads it.
#[derive(Clone, Copy, Debug)]
pub struct ChestItem {
    /// Its base item, the bitm_base row (the item's +0x464).
    pub base_item: u16,
    /// The base item's `WieldModelOverlay` (bitm_base column 0x543cc507) names a tree.
    pub has_overlay_tree: bool,
}

/// Slot 0's weight, a raise asked with the caller's blend: a human female with a chest item gets 0.1 (a base item
/// below 9, or above 12), 0.15 (9 to 11) or 0.2 (12); any other creature whose chest item names an overlay tree gets
/// the global; all else 0, and 0 throughout in combat speed.
pub fn slot0_weight(s: &Slot0) -> f32 {
    if s.human_female {
        match s.chest {
            Some(c) if !s.combat_speed => match c.base_item {
                9..=11 => 0.15,
                12 => 0.2,
                _ => 0.1,
            },
            _ => 0.0,
        }
    } else {
        match s.chest {
            Some(c) if c.has_overlay_tree && !s.combat_speed => s.global_13,
            _ => 0.0,
        }
    }
}

/// Slot 1's weight (`SetBodyOverlayWeightSlot1` 0x006A6F60, blend -1): a human out of combat speed gets the global
/// `GetGlobalFloat(0x14, .., 0.2)` if male (gender 1) and 0.1 otherwise; all else 0.
pub fn slot1_weight(human: bool, male: bool, combat_speed: bool, global_14: f32) -> f32 {
    match (human && !combat_speed, male) {
        (true, true) => global_14,
        (true, false) => 0.1,
        _ => 0.0,
    }
}

/// apr_base's human row.
pub const HUMAN: i32 = 3;

/// The two slots' weights for a creature, as `SetBodyOverlayWeightSlot0` and `...Slot1` give them.
pub fn weights(
    appearance: i32,
    gender: i32,
    chest: Option<ChestItem>,
    combat_speed: bool,
    global_13: f32,
    global_14: f32,
) -> (f32, f32) {
    let human = appearance == HUMAN;
    let slot0 = slot0_weight(&Slot0 {
        human_female: human && gender == 2,
        combat_speed,
        chest,
        global_13,
    });
    (slot0, slot1_weight(human, gender == 1, combat_speed, global_14))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A human female in chest armour of the class given, the class naming no row and +0xB29 clear.
    fn female_in(class: u16) -> Slot0 {
        Slot0 {
            human_female: true,
            chest: Some(ChestItem {
                base_item: class,
                has_overlay_tree: false,
            }),
            global_13: 0.7,
            ..Default::default()
        }
    }

    /// A creature that is not a human female, in chest armour whose class names a row or not, +0xB29 clear.
    fn other_in(has_overlay_tree: bool) -> Slot0 {
        Slot0 {
            chest: Some(ChestItem {
                base_item: 3,
                has_overlay_tree,
            }),
            global_13: 0.7,
            ..Default::default()
        }
    }

    fn chest(class: u16) -> ChestItem {
        ChestItem {
            base_item: class,
            has_overlay_tree: false,
        }
    }

    /// A human female's chest class below 9 gives 0.1 (0x006A6EEF -> 0x006A6F0B), 9 to 11 0.15 (0x006A6EF4 ->
    /// 0x006A6F03), 12 0.2 (0x006A6EFB) and above 12 falls back to 0.1 (0x006A6EF9 JNZ -> 0x006A6F0B); with no chest
    /// item she gets 0 (0x006A6EE3), and +0xB29 zeroes her weight, even in the heaviest armour (0x006A6EDF).
    #[test]
    fn a_human_females_weight_is_her_chests_class() {
        let classes: [(&[u16], f32); 4] = [
            (&[0, 1, 5, 8], 0.1),
            (&[9, 10, 11], 0.15),
            (&[12], 0.2),
            (&[13, 20, 255, u16::MAX], 0.1),
        ];
        for (classes, weight) in classes {
            for &class in classes {
                assert_eq!(slot0_weight(&female_in(class)), weight, "class {class}");
                let mut combat = female_in(class);
                combat.combat_speed = true;
                assert_eq!(slot0_weight(&combat), 0.0, "class {class} in combat");
            }
        }
        let mut s = female_in(12);
        s.chest = None;
        assert_eq!(slot0_weight(&s), 0.0);
    }

    /// Anyone else whose chest class names a row gets the global 0x13 as it is (0x006A6E5A-0x006A6E99); one whose class
    /// names no row gets 0, whatever the global (0x006A6E5F -> 0x006A6EB9), as does one in combat though the row is
    /// named (+0xB29, 0x006A6E66 -> 0x006A6EB9) and one with no chest item (0x006A6E21 -> 0x006A6EB9).
    #[test]
    fn anyone_else_with_a_named_row_gets_the_global() {
        assert_eq!(slot0_weight(&other_in(true)), 0.7);
        let mut s = other_in(true);
        s.global_13 = 0.25;
        assert_eq!(slot0_weight(&s), 0.25);
        assert_eq!(slot0_weight(&other_in(false)), 0.0);
        let mut combat = other_in(true);
        combat.combat_speed = true;
        assert_eq!(slot0_weight(&combat), 0.0);
        let mut bare = other_in(true);
        bare.chest = None;
        assert_eq!(slot0_weight(&bare), 0.0);
    }

    /// A human female's weight is the class's alone: a named row neither adds the global nor changes it (the branch at
    /// 0x006A6EC8 never asks GetString).
    #[test]
    fn a_human_female_ignores_the_named_row() {
        for class in [5, 10, 12, 13] {
            let mut named = female_in(class);
            named.chest = Some(ChestItem {
                base_item: class,
                has_overlay_tree: true,
            });
            assert_eq!(slot0_weight(&named), slot0_weight(&female_in(class)), "class {class}");
        }
    }

    /// Only a human (apr_base row 3) of gender 2 takes the class rule; a human male or a female of another race with a
    /// named row takes the global, and a human of gender 0 does too (0x006A6DDA, 0x006A6DEA).
    #[test]
    fn the_class_rule_is_a_human_females_only() {
        let named = Some(ChestItem {
            base_item: 12,
            has_overlay_tree: true,
        });
        assert_eq!(weights(HUMAN, 2, named, false, 0.7, 0.2).0, 0.2);
        assert_eq!(weights(HUMAN, 1, named, false, 0.7, 0.2).0, 0.7);
        assert_eq!(weights(HUMAN, 0, named, false, 0.7, 0.2).0, 0.7);
        assert_eq!(weights(1, 2, named, false, 0.7, 0.2).0, 0.7);
        assert_eq!(weights(HUMAN, 2, named, true, 0.7, 0.2).0, 0.0);
    }

    /// Slot 1: a human male (gender 1) with +0xB29 clear gets the global 0x14 as the table gives it
    /// (0x006A6F95-0x006A6FA8); a human of any gender but 1 (2, or 0) gets 0.1, whatever the global (0x006A6FB2); any
    /// other race gets 0, male or not (0x006A6F8C -> 0x006A6FBC); and +0xB29 gives everyone 0, a human male included
    /// (0x006A6F7A -> 0x006A6FBC).
    #[test]
    fn slot1_is_a_human_males_global_or_a_tenth() {
        assert_eq!(slot1_weight(true, true, false, 0.2), 0.2);
        for (human, male, combat, weight) in [
            (true, true, false, 0.45),
            (true, false, false, 0.1),
            (false, true, false, 0.0),
            (false, false, false, 0.0),
            (true, true, true, 0.0),
            (true, false, true, 0.0),
        ] {
            assert_eq!(
                slot1_weight(human, male, combat, 0.45),
                weight,
                "{human} {male} {combat}"
            );
        }
        for (appearance, gender, combat, weight) in [
            (HUMAN, 1, false, 0.45),
            (HUMAN, 2, false, 0.1),
            (HUMAN, 0, false, 0.1),
            (1, 1, false, 0.0),
            (1, 2, false, 0.0),
            (HUMAN, 1, true, 0.0),
            (HUMAN, 2, true, 0.0),
        ] {
            assert_eq!(
                weights(appearance, gender, None, combat, 0.7, 0.45).1,
                weight,
                "{appearance} {gender} {combat}"
            );
        }
    }

    /// A human woman in heavy chest armour gets the largest overlay, a man none from the chest and the global from slot
    /// 1; a dwarf nothing (0x006A6D90, 0x006A6F60).
    #[test]
    fn the_slots_follow_race_gender_and_chest() {
        assert_eq!(weights(3, 2, Some(chest(12)), false, 0.1, 0.2), (0.2, 0.1));
        assert_eq!(weights(3, 2, None, false, 0.1, 0.2), (0.0, 0.1));
        assert_eq!(weights(3, 1, Some(chest(12)), false, 0.1, 0.25), (0.0, 0.25));
        assert_eq!(weights(1, 2, Some(chest(12)), false, 0.1, 0.2), (0.0, 0.0));
    }
}
