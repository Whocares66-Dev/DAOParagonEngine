//! What is pure in resolving a character's looks (issue #392; creature/character.rs is the side that reads the install): which
//! slots a conversation's cut keeps on, and the hero's first head preset.

/// A creature's state key (`Object::state`) for a cut's actor's inventory byte (Actor::ClearUnmaskedSlots 0x007CD1C0; DAOLib
/// dev/CUTSCENE.md "Actors: binding and the end"): the slots it keeps on.
pub const CUT_WORN: &str = "cut_worn";

/// Whether a cut's actor's inventory byte keeps an inventory slot on (Actor::ClearUnmaskedSlots 0x007CD1C0): bit 1 MAIN, 2
/// OFFHAND and RANGEDAMMO, 4 CHEST, 8 HEAD, 0x10 BOOTS, 0x20 GLOVES (CAppearance::SlotOfInventorySlot 0x007480D0 has the
/// numbers); any other slot, the cloak's, stays.
pub fn cut_keeps(inventory: i32, slot: i32) -> bool {
    let bit = match slot {
        0 => 0x01,
        1 | 2 => 0x02,
        4 => 0x04,
        5 => 0x08,
        6 => 0x10,
        7 => 0x20,
        _ => return true,
    };
    inventory & bit != 0
}

/// The first head preset of a race (1 dwarf, 2 elf, 3 human) and gender (1 male, 2 female); empty for another.
pub fn hero_preset(race: Option<i32>, gender: Option<i32>) -> String {
    let race = match race {
        Some(1) => 'd',
        Some(2) => 'e',
        Some(3) => 'h',
        _ => return String::new(),
    };
    let gender = if gender == Some(2) { 'f' } else { 'm' };
    format!("{race}{gender}_cps_p01.mop")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The byte of the conversations' line cuts, 55 (0x37), takes the helmet alone off, and 255 nothing; a bit clear takes that
    /// slot off, and the cloak is no bit's (0x007CD1C0).
    #[test]
    fn a_cuts_inventory_byte_keeps_its_bits_slots_on() {
        for slot in [0, 1, 2, 4, 6, 7, 8] {
            assert!(cut_keeps(55, slot), "slot {slot}");
        }
        assert!(!cut_keeps(55, 5));
        assert!((0..10).all(|slot| cut_keeps(255, slot)));
        assert!(!cut_keeps(0xFD, 1) && !cut_keeps(0xFD, 2) && cut_keeps(0xFD, 0));
        assert!((0..10).all(|slot| cut_keeps(0, slot) == matches!(slot, 3 | 8 | 9)));
    }

    /// The preset is the race's letter and the gender's, empty before a race is chosen.
    #[test]
    fn the_hero_preset_is_the_races_and_genders() {
        assert_eq!(hero_preset(Some(3), Some(2)), "hf_cps_p01.mop");
        assert_eq!(hero_preset(Some(1), None), "dm_cps_p01.mop");
        assert_eq!(hero_preset(None, Some(1)), "");
    }
}
