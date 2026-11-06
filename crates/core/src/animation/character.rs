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

/// The mesh nodes a model's chest slot is drawn by, in the order the exe tries them: `<chest>` is the first of these the model has
/// (`s_chestNodeNames`, three 28-byte names; ApplyMaterialOverrides 0x00A5DEC0, RemoveEquipmentPart, MML 0x006B7400).
pub const CHEST_NODES: [&str; 3] = ["ArmorM1", "RobeM1", "ClothesM1"];

/// The mesh node an appearance slot's tint block names (CAppearance::EquipmentPartName 0x00748120's table 0xC36D18: 0 `<chest>`, 1
/// GlovesM1, 2 BootsM1, 5 HelmetM1, 6 CloakM1), resolved against the model: a block names one mesh and ApplyMaterialOverrides
/// (0x00A5DEC0) tints that mesh alone, the chest's being the first of [`CHEST_NODES`] the model has. `None` where the slot names no
/// mesh or the model has none of its candidates (the exe tints nothing then).
pub fn tinted_node(slot: usize, has_node: impl Fn(&str) -> bool) -> Option<&'static str> {
    match slot {
        0 => CHEST_NODES.into_iter().find(|n| has_node(n)),
        1 => Some("GlovesM1").filter(|n| has_node(n)),
        2 => Some("BootsM1").filter(|n| has_node(n)),
        5 => Some("HelmetM1").filter(|n| has_node(n)),
        6 => Some("CloakM1").filter(|n| has_node(n)),
        _ => None,
    }
}

/// The scale a model is drawn at, from its appearance's row of apr_base (CAppearance::ApplyModelScale 0x006A13C0, called at the end
/// of SetupHeadParts 0x006BFCD0): ModelScaleX, ModelScaleY and ModelScaleZ (0xA3977767, 0xBA8C4626, 0x91A115E5), all three or
/// none: the first column the row cannot give leaves the model unscaled (CRules::GetFloat false). `cell` reads a column of the
/// row by name. The exe hands the three to the model's slot 0x7C (Object::SetRootNodeScale 0x00542FE0), which stores them as
/// the root node's scale and marks it dirty: every node under it, hooks and attached models included, takes it; the walk
/// capsule and personal space, which read other columns, are not in it.
pub fn model_scale(cell: impl Fn(&str) -> Option<f32>) -> Option<[f32; 3]> {
    Some([cell("ModelScaleX")?, cell("ModelScaleY")?, cell("ModelScaleZ")?])
}

/// Whether a model of apr_base's `ModelType` gets [`model_scale`]: SetupHeadParts (0x006BFCD0) switches on GetModelKind - 1
/// (its table at 0x006C0498) and only kinds 1, 2, 4 and 8, the types s, w, h and p, reach the tail that calls
/// ApplyModelScale; every other kind returns at 0x006BFF31 with no scale (DAOLib dev/CHARACTERS.md).
pub fn takes_model_scale(model_type: &str) -> bool {
    matches!(
        model_type.chars().next().map(|c| c.to_ascii_lowercase()),
        Some('s' | 'w' | 'h' | 'p')
    )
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

    /// A chest block tints the first of ArmorM1, RobeM1 and ClothesM1 the model has, and a named piece only its own mesh.
    #[test]
    fn a_tint_block_names_one_mesh() {
        let has = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
        assert_eq!(tinted_node(0, has(&["RobeM1", "ClothesM1"])), Some("RobeM1"));
        assert_eq!(tinted_node(0, has(&["ClothesM1", "ArmorM1"])), Some("ArmorM1"));
        assert_eq!(tinted_node(0, has(&["GlovesM1"])), None);
        assert_eq!(tinted_node(1, has(&["ArmorM1", "GlovesM1"])), Some("GlovesM1"));
        assert_eq!(tinted_node(2, has(&["GlovesM1"])), None);
        assert_eq!(tinted_node(3, has(&["GlovesM1"])), None);
    }

    /// The preset is the race's letter and the gender's, empty before a race is chosen.
    #[test]
    fn only_the_kinds_that_reach_the_head_setups_tail_are_scaled() {
        for t in ["s", "W", "h", "p"] {
            assert!(takes_model_scale(t), "{t}");
        }
        for t in ["", "c", "x"] {
            assert!(!takes_model_scale(t), "{t}");
        }
    }

    #[test]
    fn a_model_scale_is_all_three_columns_or_none() {
        let row = |missing: &'static str| {
            move |c: &str| match c {
                _ if c == missing => None,
                "ModelScaleX" => Some(0.92),
                "ModelScaleY" => Some(0.93),
                _ => Some(0.94),
            }
        };
        assert_eq!(model_scale(row("")), Some([0.92, 0.93, 0.94]));
        for column in ["ModelScaleX", "ModelScaleY", "ModelScaleZ"] {
            assert_eq!(model_scale(row(column)), None, "{column}");
        }
    }

    #[test]
    fn the_hero_preset_is_the_races_and_genders() {
        assert_eq!(hero_preset(Some(3), Some(2)), "hf_cps_p01.mop");
        assert_eq!(hero_preset(Some(1), None), "dm_cps_p01.mop");
        assert_eq!(hero_preset(None, Some(1)), "");
    }
}
