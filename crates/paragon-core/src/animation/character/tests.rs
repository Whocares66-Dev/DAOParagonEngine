use super::*;
use crate::math::Vec3;

/// ApplyHeraldry (0x006A1290) looks up the unsigned slot byte in table 99, even for 0 and 255.
/// SetWeaponHeraldryMap (0x00A675D0) leaves the material alone for a missing or empty cell.
#[test]
fn heraldry_uses_the_slot_byte_as_the_row_in_table_99() {
    for (byte, row, cell, expected) in [
        (0, 0, Some("h0"), Some("h0")),
        (3, 3, Some("h3"), Some("h3")),
        (5, 5, Some("h5"), Some("h5")),
        (7, 7, Some(""), None),
        (9, 9, Some("h9"), Some("h9")),
        (200, 200, None, None),
        (0xff, 255, Some("h255"), Some("h255")),
    ] {
        let read = std::cell::RefCell::new(Vec::new());
        let file = apply_heraldry(byte, |table, index| {
            read.borrow_mut().push((table, index));
            cell.map(str::to_owned)
        });
        assert_eq!(read.into_inner(), [(99, row)]);
        assert_eq!(file.as_deref(), expected, "row {row}");
    }
}

/// SetWeaponHeraldryMap 0x00A675D0 (0x00A6760E): a name of no length sets nothing, whichever row held it, so the
/// weapon's materials keep their own map.
#[test]
fn set_weapon_heraldry_map_0x00a675d0_an_empty_name_sets_nothing() {
    for row in [0, 3, 0xFF] {
        assert_eq!(apply_heraldry(row, |_, _| Some(String::new())), None, "row {row}");
    }
}

/// SetWeaponHeraldryMap 0x00A675D0 (0x00A676A1: the caller's name pushed for SetTextureParameter untouched): a name
/// of any length is the map set, as the cell holds it: its case, its extension and a lone character kept.
#[test]
fn set_weapon_heraldry_map_0x00a675d0_a_name_is_set_as_it_stands() {
    for name in ["Heraldry_Lion", "w_HER_001a_0d.dds", "x", " "] {
        assert_eq!(
            apply_heraldry(4, |_, _| Some(name.to_string())).as_deref(),
            Some(name),
            "{name:?}"
        );
    }
}

/// A quarter turn about +Z, which takes +Y to -X.
fn quarter_z() -> crate::math::Quat {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    crate::math::Quat::from_xyzw(0.0, 0.0, s, s)
}

fn near(a: Vec3, b: [f32; 3]) -> bool {
    a.to_array().iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// AttachWeaponToNode (0x00A66B70) gates the offsets on weaponparts, scales only the female
/// appearance by 0.2 and defaults a missing chest cell to 0.02 (0x00A66CA0..0x00A66D06).
#[test]
fn weapon_offset_uses_the_node_flag_gender_and_three_table_cells() {
    for (node, gender, appearance, chest, weapon, expected) in [
        (Some(false), 1, Some(0.5), Some(0.25), Some(0.125), 0.0),
        (None, 2, Some(0.5), Some(0.25), Some(0.125), 0.0),
        (Some(true), 1, Some(0.5), Some(0.25), Some(0.125), 0.875),
        (Some(true), 1, Some(0.5), Some(-0.25), Some(-0.25), 0.0),
        (Some(true), 0, Some(0.5), Some(0.0), Some(0.0), 0.5),
        (Some(true), 1, Some(0.5), Some(0.0), Some(0.0), 0.5),
        (Some(true), 2, Some(0.5), Some(0.0), Some(0.0), 0.1),
        (Some(true), 3, Some(0.5), Some(0.0), Some(0.0), 0.5),
        (Some(true), 2, Some(0.0), Some(0.25), Some(0.125), 0.375),
        (Some(true), 1, Some(0.0), None, Some(0.0), 0.02),
        (Some(true), 1, None, Some(0.25), None, 0.25),
        (Some(true), 1, Some(0.0), Some(0.0), Some(0.0), 0.0),
    ] {
        assert_eq!(
            weapon_offset(node, gender, appearance, chest, weapon),
            expected,
            "{node:?} {gender} {appearance:?} {chest:?} {weapon:?}"
        );
    }
}

/// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a body without the node the row names attaches nothing,
/// whatever the push (`JZ 0x00a66e24` at 0x00A66C47, answering false at 0x00A66E3B), with no fallback place.
#[test]
fn attach_weapon_to_node_0x00a66b70_attaches_nothing_without_the_node() {
    let turn = crate::math::Quat::IDENTITY;
    assert_eq!(attach_weapon_to_node(None, turn, 0.0), None);
    assert_eq!(attach_weapon_to_node(None, turn, 0.05), None);
}

/// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a push left at 0 (a node whose weaponparts row has no
/// WeaponOffset, `JZ 0x00a66d0a` at 0x00A66C78) attaches the weapon on the node itself, whatever the node's turn.
#[test]
fn attach_weapon_to_node_0x00a66b70_puts_a_weapon_with_no_push_on_the_node() {
    let at = attach_weapon_to_node(Some(quarter_z()), crate::math::Quat::IDENTITY, 0.0);
    assert_eq!(at, Some(Vec3::ZERO));
}

/// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a push within the tolerance of zero, the ends included
/// (`Math::IsWithinTolerance` 0x004EDDE0, `JNZ 0x00a66dd0` at 0x00A66D40), is no push; one past it is taken whole.
#[test]
fn attach_weapon_to_node_0x00a66b70_takes_a_push_within_the_tolerance_as_none() {
    let turn = crate::math::Quat::IDENTITY;
    for push in [1e-6, -1e-6, 0.5e-6] {
        assert_eq!(
            attach_weapon_to_node(Some(turn), turn, push),
            Some(Vec3::ZERO),
            "{push}"
        );
    }
    for push in [2e-6, -2e-6] {
        assert_eq!(
            attach_weapon_to_node(Some(turn), turn, push),
            Some(Vec3::new(0.0, push, 0.0))
        );
    }
}

/// AttachWeaponToNode (0x00A66B70) transforms the creature's +Y into the node's frame using
/// the node's conjugate, then scales it by the offset (0x00A66D86..0x00A66DAE).
#[test]
fn attachment_push_follows_the_creatures_y_in_the_nodes_frame() {
    let identity = crate::math::Quat::IDENTITY;
    let turn = quarter_z();
    for (node, creature, expected) in [
        (identity, identity, [0.0, 0.05, 0.0]),
        (turn, identity, [0.05, 0.0, 0.0]),
        (turn, turn, [0.0, 0.05, 0.0]),
        (identity, turn, [-0.05, 0.0, 0.0]),
    ] {
        let at = attach_weapon_to_node(Some(node), creature, 0.05).unwrap();
        assert!(near(at, expected), "{at:?} expected {expected:?}");
    }
}

/// `CAppearance::LoadFromStruct` (0x0074A890): with the heraldry list in the save, slot `i` takes element `i`
/// through `SetSlotHeraldry` (0x0074AA62), over what was written there.
#[test]
fn load_from_struct_0x0074a890_gives_each_slot_its_list_byte() {
    let mut looks = SlotLooks::default();
    looks.set_slot_heraldry(2, 40);
    looks.load_from_struct(&[10, 11, 12, 13, 14, 15, 16]);
    assert_eq!(looks.heraldry, [10, 11, 12, 13, 14, 15, 16].map(Some));
    assert_eq!(looks.saved_heraldry(), [10, 11, 12, 13, 14, 15, 16]);
}

/// `CAppearance::LoadFromStruct` (0x0074A890): a saved byte of [`UNSET_HERALDRY`] makes the slot read as one
/// nothing wrote, as the reset to 0xFF before the list (0x0074AA19 to 0x0074AA32) leaves it.
#[test]
fn load_from_struct_0x0074a890_unset_bytes_save_back_as_unset() {
    let mut looks = SlotLooks::default();
    looks.set_slot_heraldry(5, 3);
    looks.load_from_struct(&[UNSET_HERALDRY; APPEARANCE_SLOTS]);
    assert_eq!(looks.saved_heraldry(), [UNSET_HERALDRY; APPEARANCE_SLOTS]);
}

/// `CAppearance::LoadFromStruct` (0x0074A890): a save without the list (`HasField` false, 0x0074AA14) touches no
/// slot.
#[test]
fn load_from_struct_0x0074a890_no_list_leaves_the_slots() {
    let mut looks = SlotLooks::default();
    looks.set_slot_heraldry(1, 8);
    let before = looks;
    looks.load_from_struct(&[]);
    assert_eq!(looks, before);
}

/// A part's tint mask colours, element i all i, and a block whose four vectors are 100, 200, 300 and 400 plus their
/// component, so every value says where it came from.
fn skin_case() -> ([[f32; 4]; 10], [[f32; 4]; 4]) {
    let colours = std::array::from_fn(|i| [i as f32; 4]);
    let block = std::array::from_fn(|v| std::array::from_fn(|c| (100 * (v + 1) + c) as f32));
    (colours, block)
}

/// `CopyTintBlockToTintMaskColors` (0x006AB2A0): element 0's alpha takes the block's +0x28, the diffuse opacity's
/// (label 14008, 0x006AB2C0), element 1's its +0x38, the specular opacity's (14009, 0x006AB2E1), and elements 8 and
/// 9 its +0x3C and +0x7C whole, the alpha channel's diffuse (14006, 0x006AB336) and specular colour (14007,
/// 0x006AB35F); the red, green and blue channels' colours, elements 2 to 7, and the opacities' x, y and z stay the
/// part's. The one block goes alike into every part (ApplySkinTintToParts 0x007494D0, 0x00749510 to 0x0074955E) and
/// into the instance's own array or a copy of the material's (CopyNeckTintToBody 0x006B747E, 0x006B74D3).
#[test]
fn copy_tint_block_takes_the_skin_alone() {
    assert_eq!(TINT_MASK_SKIN_LABELS, [14008, 14009, 14006, 14007]);
    let (own, block) = skin_case();
    let mut colours = own;
    copy_tint_block_to_tint_mask_colors(&mut colours, block);
    assert_eq!(colours[0], [0.0, 0.0, 0.0, 103.0]);
    assert_eq!(colours[1], [1.0, 1.0, 1.0, 203.0]);
    assert_eq!(colours[2..8], own[2..8]);
    assert_eq!(colours[8], block[2]);
    assert_eq!(colours[9], block[3]);
}

/// The count against 0, 1, 8 and 9 (0x006AB2BC, 0x006AB2D9, 0x006AB30C, 0x006AB33B): an array of eight takes the
/// opacities' alphas alone and stays eight long; one of nine takes element 8 too but not 9; an empty one is left as
/// it is (0x006AB2AB).
#[test]
fn copy_tint_block_writes_only_the_elements_the_array_holds() {
    let (full, block) = skin_case();
    let mut eight = full[..8].to_vec();
    copy_tint_block_to_tint_mask_colors(&mut eight, block);
    assert_eq!(eight[0], [0.0, 0.0, 0.0, 103.0]);
    assert_eq!(eight[1], [1.0, 1.0, 1.0, 203.0]);
    assert_eq!(eight[2..], full[2..8]);
    let mut nine = full[..9].to_vec();
    copy_tint_block_to_tint_mask_colors(&mut nine, block);
    assert_eq!(nine[8], block[2]);
    let mut one = full[..1].to_vec();
    copy_tint_block_to_tint_mask_colors(&mut one, block);
    assert_eq!(one, vec![[0.0, 0.0, 0.0, 103.0]]);
    let mut none: Vec<[f32; 4]> = Vec::new();
    copy_tint_block_to_tint_mask_colors(&mut none, block);
}

/// A model's node lookup over a list of names, whatever their case.
fn model(names: &'static [&'static str]) -> impl Fn(&str) -> bool {
    move |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n))
}

/// Slot 0 through FindEquipmentPartNode (0x006A1090 from 0x006B7450): the chest takes the skin on the first of
/// ArmorM1, RobeM1 and ClothesM1 the model has, and no other chest node.
#[test]
fn the_morph_skin_goes_to_the_first_chest_node_alone() {
    let has = model(&["ClothesM1", "RobeM1", "ArmorM1"]);
    assert!(takes_morph_skin("ArmorM1", &has));
    assert!(!takes_morph_skin("RobeM1", &has));
    assert!(!takes_morph_skin("ClothesM1", &has));
    let has = model(&["ClothesM1", "RobeM1"]);
    assert!(takes_morph_skin("RobeM1", &has));
    assert!(!takes_morph_skin("ClothesM1", &has));
    let has = model(&["ClothesM1"]);
    assert!(takes_morph_skin("ClothesM1", &has));
}

/// Slots 1 and 2 (the loop to < 3, 0x006B750C): GlovesM1 and BootsM1 take the skin where the model has them.
#[test]
fn the_morph_skin_goes_to_the_gloves_and_boots() {
    let has = model(&["ArmorM1", "GlovesM1", "BootsM1"]);
    assert!(takes_morph_skin("GlovesM1", &has));
    assert!(takes_morph_skin("BootsM1", &has));
}

/// The walk stops at slot 3 (0x006B750C): the helmet, the cloak and the head's parts keep their own tint mask.
#[test]
fn no_node_past_the_boots_takes_the_morph_skin() {
    let has = model(&["ArmorM1", "HelmetM1", "CloakM1", "FaceM1", "HairM1", "NeckM1", "EyesM1"]);
    for node in ["HelmetM1", "CloakM1", "FaceM1", "HairM1", "NeckM1", "EyesM1"] {
        assert!(!takes_morph_skin(node, &has), "{node}");
    }
}

/// 0x006B745C: a slot whose node the model lacks is skipped and the walk goes on, so boots still take it with no
/// chest and no gloves.
#[test]
fn a_missing_slot_does_not_stop_the_walk() {
    let has = model(&["BootsM1", "HelmetM1"]);
    assert!(takes_morph_skin("BootsM1", &has));
    assert!(!takes_morph_skin("GlovesM1", &has));
    assert!(!takes_morph_skin("ArmorM1", &has));
}

/// A model with none of the nodes has no node take the skin, even one asked for by a chest name.
#[test]
fn a_model_without_the_nodes_takes_no_morph_skin() {
    let has = model(&[]);
    for node in CHEST_NODES.into_iter().chain(["GlovesM1", "BootsM1"]) {
        assert!(!takes_morph_skin(node, &has), "{node}");
    }
}

/// The model's node lookup ignores case: a node written in lower case is the slot's node.
#[test]
fn the_morph_skin_node_matches_whatever_its_case() {
    let has = model(&["armorm1", "GLOVESM1"]);
    assert!(takes_morph_skin("ArmorM1", &has));
    assert!(takes_morph_skin("armorm1", &has));
    assert!(takes_morph_skin("glovesm1", &has));
}

/// RebuildAppearanceFromEquipment (0x006C1BF0) sets the look again (SetAppearance 0x006C1400) only where
/// IsDifferentFrom (0x00747EF0 at 0x006C1D52) finds it changed: a creature released from a cut that took its helmet
/// off is drawn again only if it wears a helmet; a bareheaded one, or one the cut kept everything on, is not.
#[test]
fn a_release_redraws_only_a_look_that_changes() {
    let helmet_off = Some(0x37);
    let everything = Some(0xFF);
    assert!(wears_otherwise([4, 5], None, helmet_off), "the helmet comes back");
    assert!(!wears_otherwise([4, 6], None, helmet_off), "bareheaded: the same look");
    assert!(
        !wears_otherwise([0, 4, 5], None, everything),
        "the cut took nothing off"
    );
    assert!(!wears_otherwise([], None, helmet_off), "nothing worn");
}

/// `Actor::Bind` 0x007E36B0 (0x007E3C07..0x007E3C4F): the mapped creature's look, copied and cleared of the slots
/// the actor's inventory byte does not keep (ClearUnmaskedSlots 0x007CD1C0 at 0x007E3C29), is set on it
/// (SetAppearance 0x006C1400) only where it differs from what it wears (IsDifferentFrom 0x00747EF0): a byte that
/// keeps every worn slot changes nothing; one that takes the worn helmet off does.
#[test]
fn actor_bind_0x007e36b0_sets_the_look_only_where_the_cut_changes_it() {
    let worn = [0, 4, 5];
    assert!(!wears_otherwise(worn, Some(0x3F), None), "every slot kept");
    assert!(wears_otherwise(worn, Some(0x3F & !0x08), None), "the head taken off");
    assert!(
        !wears_otherwise([0, 4], Some(0x3F & !0x08), None),
        "no helmet worn to take off"
    );
}

/// IsDifferentFrom (0x00747EF0) compares the appearance's seven slots alone: an inventory slot with none
/// (SlotOfInventorySlot 0x007480D0 answers NO_SLOT: 3, and past the cloak) never makes two looks differ, and the
/// cloak (8), which no cut's inventory byte takes off (ClearUnmaskedSlots 0x007CD1C0), is the same under any two.
#[test]
fn a_slot_the_appearance_lacks_or_the_cloak_never_differs() {
    assert!(
        !wears_otherwise([3, 8, 9, 10], None, Some(0)),
        "a cut taking everything off"
    );
    assert!(!wears_otherwise([3, 8, 9, 10], Some(0x01), Some(0x3E)));
}

/// The offhand (1) and the ranged ammunition (2) share appearance slot 4 (SlotOfInventorySlot 0x007480D0) and the
/// cut's bit 0x02: either worn makes the looks differ where one byte keeps it and the other does not.
#[test]
fn the_offhand_and_the_ammunition_differ_on_one_bit() {
    for slot in [1, 2] {
        assert!(wears_otherwise([slot], None, Some(0xFF & !0x02)), "{slot}");
        assert!(wears_otherwise([slot], Some(0x02), Some(0x01)), "{slot}");
        assert!(!wears_otherwise([slot], Some(0x02), Some(0x03)), "{slot}");
    }
}

/// Each of the main hand (bit 0x01), chest (0x04), head (0x08), boots (0x10) and gloves (0x20) is told apart by its
/// own bit (ClearUnmaskedSlots 0x007CD1C0): a worn slot differs where its bit differs between the two bytes, and
/// not where another slot's bit does.
#[test]
fn each_worn_slot_differs_on_its_own_bit() {
    for (slot, bit) in [(0, 0x01), (4, 0x04), (5, 0x08), (6, 0x10), (7, 0x20)] {
        assert!(wears_otherwise([slot], Some(bit), Some(0)), "{slot}");
        assert!(wears_otherwise([slot], Some(0x3F & !bit), Some(0x3F)), "{slot}");
        assert!(
            !wears_otherwise([slot], Some(0x3F & !bit), Some(0)),
            "{slot}: other bits only"
        );
        assert!(!wears_otherwise([slot], Some(bit), None), "{slot}: kept both ways");
    }
}

/// ApplyFacialHairColor (0x006A0FA0) copies label 14000 whole, including alpha.
/// An unnamed slot keeps the constructor's white (0x00748280).
#[test]
fn facial_hair_uses_the_file_colour_or_white() {
    for (colour, expected) in [(Some([0.2, 0.3, 0.4, 0.5]), [0.2, 0.3, 0.4, 0.5]), (None, [1.0; 4])] {
        assert_eq!(apply_facial_hair_color(colour), expected);
    }
}

/// `CCCreature::ApplyHeadMorph` (0x006BD700) colours the face with block 10 (0x006BDAF3) and the hair with block 11
/// (0x006BDB7C), and no other mesh.
#[test]
fn apply_head_morph_0x006bdaf3_the_face_takes_block_10_and_the_hair_block_11() {
    assert_eq!(FACIAL_HAIR_SLOTS, [("facem1", 10), ("hairm1", 11)]);
}

/// The inventory slots 0 to 19 a cut's inventory byte takes off, in order.
fn cleared_by(inventory: i32) -> Vec<i32> {
    (0..20).filter(|slot| !cut_keeps(inventory, *slot)).collect()
}

/// ClearUnmaskedSlots (0x007CD1C0): bit 0x01 clear takes the main hand (0) off and nothing else (0x007CD1C8), 0x02
/// the off hand (1) and the ranged ammunition (2) together (0x007CD1DC), and 0x04 the chest (4), 0x08 the head (5),
/// 0x10 the boots (6) and 0x20 the gloves (7) each alone (0x007CD1FB to 0x007CD23E); set, each keeps its slots.
#[test]
fn clear_unmasked_slots_each_bit_governs_its_slots() {
    let rows: [(i32, &[i32]); 6] = [
        (0x01, &[0]),
        (0x02, &[1, 2]),
        (0x04, &[4]),
        (0x08, &[5]),
        (0x10, &[6]),
        (0x20, &[7]),
    ];
    for (bit, slots) in rows {
        assert_eq!(cleared_by(0x3F & !bit), slots, "bit {bit:#x}");
        assert!(slots.iter().all(|slot| cut_keeps(bit, *slot)), "bit {bit:#x}");
    }
}

/// ClearUnmaskedSlots (0x007CD1C0) ignores the two high bits and never clears the cloak,
/// slot 3 or the dog's slots. Conversation line cuts use 0x37 to hide just the helmet.
#[test]
fn inventory_masks_clear_only_the_selected_slots() {
    let cases: [(i32, &[i32]); 7] = [
        (0, &[0, 1, 2, 4, 5, 6, 7]),
        (0x08, &[0, 1, 2, 4, 6, 7]),
        (0x15, &[1, 2, 5, 7]),
        (0x2A, &[0, 4, 6]),
        (0x37, &[5]),
        (0x3D, &[1, 2]),
        (0x3F, &[]),
    ];
    for (mask, cleared) in cases {
        assert_eq!(cleared_by(mask), cleared, "{mask:#x}");
        assert_eq!(cleared_by(mask | 0xC0), cleared, "{mask:#x} with high bits");
    }
}

/// Every equipment node a model can have, for the tests of FindEquipmentPartNode (0x006A1090).
const EVERY_PART: [&str; 7] = [
    "ArmorM1",
    "RobeM1",
    "ClothesM1",
    "GlovesM1",
    "BootsM1",
    "HelmetM1",
    "CloakM1",
];

/// FindEquipmentPartNode (0x006A1090) finds no node on an empty model.
/// EquipmentPartName (0x00748120) returns an empty name for a byte above 6.
#[test]
fn find_equipment_part_node_requires_a_model_node_and_an_appearance_slot() {
    for slot in 0..10 {
        assert_eq!(tinted_node(slot, |_| false), None, "slot {slot}");
    }
    for slot in [7, 8, 0x7F, 0x80, 255] {
        assert_eq!(tinted_node(slot, |_| true), None, "slot {slot}");
    }
}

/// EquipmentPartName (0x00748120, table initialized at 0x00AD1FF0) names both hands.
/// FindEquipmentPartNode (0x006A1090) looks them up like every non-chest name.
#[test]
fn equipment_part_node_looks_up_both_hand_names() {
    for (slot, name) in [(3, "<main_weapon>"), (4, "<offhand_weapon>")] {
        assert_eq!(tinted_node(slot, |node| node == name), Some(name));
    }
}

/// `<chest>` is the first of the chest nodes the model has, tried in table order, and the walk stops at the first
/// it finds (0x006A1110..0x006A1132).
#[test]
fn find_equipment_part_node_chest_is_the_first_chest_node_the_model_has() {
    let chests = ["ArmorM1", "RobeM1", "ClothesM1"];
    for (i, chest) in chests.iter().enumerate() {
        let asked = std::cell::RefCell::new(Vec::new());
        let found = tinted_node(0, |n| {
            asked.borrow_mut().push(n.to_owned());
            chests[i..].contains(&n)
        });
        assert_eq!(found, Some(*chest));
        assert_eq!(*asked.borrow(), chests[..=i], "tried in order, stopping at the find");
    }
}

/// A model with none of the chest nodes finds no chest, whatever other equipment nodes it has (the loop ends after
/// three).
#[test]
fn find_equipment_part_node_chest_without_chest_nodes_finds_none() {
    let others = ["GlovesM1", "BootsM1", "HelmetM1", "CloakM1"];
    assert_eq!(tinted_node(0, |n| others.contains(&n)), None);
}

/// A named slot finds its own node where the model has it, and none where it does not (0x006A1136..0x006A1148).
#[test]
fn find_equipment_part_node_named_slot_finds_its_own_node() {
    for (slot, name) in [(1, "GlovesM1"), (2, "BootsM1"), (5, "HelmetM1"), (6, "CloakM1")] {
        assert_eq!(tinted_node(slot, |n| n == name), Some(name), "slot {slot}");
        assert_eq!(
            tinted_node(slot, |n| n != name && EVERY_PART.contains(&n)),
            None,
            "slot {slot}"
        );
    }
}

/// apr_base's ModelType by row (table 2).
fn model_types(rows: Vec<(i32, &str)>) -> crate::test_support::TableRows {
    rows.into_iter()
        .fold(crate::test_support::TableRows::default(), |t, (row, kind)| {
            t.text(crate::TABLE_APPEARANCE, "ModelType", row, kind)
        })
}

/// GetModelKind (0x007490D0) uses the first letter of apr_base.ModelType in lower case.
/// Row zero always gives 1. Other letters, empty cells and missing rows give 0.
#[test]
fn model_kind_from_appearance_row() {
    let d = model_types(vec![
        (0, "p"),
        (1, "s"),
        (2, "W"),
        (3, "hybrid"),
        (4, "P"),
        (5, "Sx"),
        (6, ""),
        (7, "c"),
    ]);
    for (row, expected) in [(0, 1), (1, 1), (2, 2), (3, 4), (4, 8), (5, 1), (6, 0), (7, 0), (8, 0)] {
        assert_eq!(get_model_kind(&d, row), expected, "row {row}");
    }
}

/// A tint block whose forty floats all differ, and differ from another base's.
fn block(base: f32) -> TintColours {
    std::array::from_fn(|i| {
        let v = base + i as f32;
        [v, v + 0.25, v + 0.5, v + 0.75]
    })
}

/// The five files, each its own block.
fn files() -> HeadTintFiles {
    HeadTintFiles {
        body: Some(block(100.0)),
        skin: Some(block(200.0)),
        eyes: Some(block(300.0)),
        hair: Some(block(400.0)),
        tattoo: Some(block(500.0)),
    }
}

/// The body's block of [`files`]: the body file with the skin file's opacity alphas and alpha channel colours.
fn body_block() -> TintColours {
    let (mut body, skin) = (block(100.0), block(200.0));
    body[0][3] = skin[0][3];
    body[1][3] = skin[1][3];
    body[8] = skin[8];
    body[9] = skin[9];
    body
}

fn colours_of(setup: &HeadPartsSetup, node: &str) -> Vec<TintColours> {
    setup
        .colours
        .iter()
        .filter(|(n, _)| *n == node)
        .map(|(_, b)| *b)
        .collect()
}

/// 0x006BFD45 and 0x006BFD54: the body's block is the body file whole (CopyColors 0x007481A0) with the skin file's
/// skin over it (CopySkinColor 0x007488F0); a file not there leaves the constructor's block (0x00748280).
#[test]
fn setup_head_parts_0x006bfcd0_makes_the_bodys_block_of_the_body_file_and_the_skins_skin() {
    let has = model(&["mesh1"]);
    let setup = setup_head_parts(MODEL_KIND_S, false, &files(), "", "", &has);
    assert_eq!(colours_of(&setup, BODY_MESH_NODE), [body_block()]);
    // No body file: the default with the skin's skin.
    let skin_only = HeadTintFiles { body: None, ..files() };
    let setup = setup_head_parts(MODEL_KIND_S, false, &skin_only, "", "", &has);
    let mut expected = TINT_BLOCK_DEFAULT;
    expected[0][3] = 200.75;
    expected[1][3] = 201.75;
    expected[8] = [208.0, 208.25, 208.5, 208.75];
    expected[9] = [209.0, 209.25, 209.5, 209.75];
    assert_eq!(colours_of(&setup, BODY_MESH_NODE), [expected]);
    // No skin file: the body file as it is. Neither: the constructor's block.
    let body_only = HeadTintFiles { skin: None, ..files() };
    let setup = setup_head_parts(MODEL_KIND_S, false, &body_only, "", "", &has);
    assert_eq!(colours_of(&setup, BODY_MESH_NODE), [block(100.0)]);
    let setup = setup_head_parts(MODEL_KIND_S, false, &HeadTintFiles::default(), "", "", &has);
    assert_eq!(colours_of(&setup, BODY_MESH_NODE), [TINT_BLOCK_DEFAULT]);
    assert_eq!(TINT_BLOCK_DEFAULT[0], [0.0; 4]);
    assert_eq!(TINT_BLOCK_DEFAULT[1], [0.0; 4]);
    assert!(TINT_BLOCK_DEFAULT[2..].iter().all(|c| *c == TINT_BLOCK_DEFAULT_COLOUR));
}

/// CopySkinColor (0x007488F0): the floats at +0x28 and +0x38 and the vectors at +0x3C and +0x7C, nothing else.
#[test]
fn copy_skin_color_0x007488f0_copies_the_opacity_alphas_and_the_alpha_channel() {
    let (mut dst, src) = (block(1.0), block(50.0));
    copy_skin_color(&mut dst, &src);
    let was = block(1.0);
    assert_eq!(dst[0], [was[0][0], was[0][1], was[0][2], src[0][3]]);
    assert_eq!(dst[1], [was[1][0], was[1][1], was[1][2], src[1][3]]);
    assert_eq!(dst[2..8], was[2..8]);
    assert_eq!(dst[8], src[8]);
    assert_eq!(dst[9], src[9]);
}

/// CopyOtherColors (0x00748930): the opacities' first three floats and the six channel colours; the skin stays.
#[test]
fn copy_other_colors_0x00748930_copies_all_but_the_skin() {
    let (mut dst, src) = (block(1.0), block(50.0));
    copy_other_colors(&mut dst, &src);
    let was = block(1.0);
    assert_eq!(dst[0], [src[0][0], src[0][1], src[0][2], was[0][3]]);
    assert_eq!(dst[1], [src[1][0], src[1][1], src[1][2], was[1][3]]);
    assert_eq!(dst[2..8], src[2..8]);
    assert_eq!(dst[8], was[8]);
    assert_eq!(dst[9], was[9]);
}

/// 0x006BFE55 and 0x006BFE72: a whole model's mesh1 takes the body tint mask where it names a file and the body's
/// block; nothing else is written and no part takes a skin.
#[test]
fn setup_head_parts_0x006bfcd0_gives_a_whole_models_mesh1_the_mask_and_the_bodys_block() {
    let has = model(&["mesh1", "FaceM1", "EyesM1"]);
    for kind in [MODEL_KIND_S, MODEL_KIND_W] {
        let setup = setup_head_parts(kind, false, &files(), "paint_mask", "tattoo_mask", &has);
        assert_eq!(setup.masks, [(BODY_MESH_NODE, "paint_mask".to_owned())]);
        assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
        assert_eq!(setup.parts_skin, None);
        assert!(setup.built);
        // An empty mask name sets no mask (0x00A5D23D); the colours are set all the same.
        let setup = setup_head_parts(kind, false, &files(), "", "", &has);
        assert!(setup.masks.is_empty());
        assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
        assert!(setup.built);
    }
}

/// 0x006BFE76: the colours' call answers false for a model without mesh1 (0x00A5D1E3) and the function leaves
/// before its tail.
#[test]
fn setup_head_parts_0x006bfcd0_leaves_a_whole_model_without_mesh1_unbuilt() {
    let has = model(&["body", "FaceM1"]);
    for kind in [MODEL_KIND_S, MODEL_KIND_W] {
        let setup = setup_head_parts(kind, false, &files(), "paint_mask", "", &has);
        assert!(setup.colours.is_empty());
        assert!(!setup.built);
    }
}

/// 0x006BFF86: a kind H's mesh1 takes the mask and the body's block only where the mask names a file; the tail is
/// reached either way, whether or not the model has mesh1.
#[test]
fn setup_head_parts_0x006bfcd0_tints_a_kind_h_body_only_with_a_body_tint_mask() {
    let none = model(&[]);
    let setup = setup_head_parts(MODEL_KIND_H, true, &files(), "paint_mask", "", &none);
    assert_eq!(setup.masks, [(BODY_MESH_NODE, "paint_mask".to_owned())]);
    assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
    assert!(setup.built);
    let setup = setup_head_parts(MODEL_KIND_H, true, &files(), "", "", &none);
    assert!(setup.masks.is_empty());
    assert!(setup.colours.is_empty());
    assert!(setup.built);
}

/// 0x006C0057 to 0x006C00B4: a morph-less kind H's face takes the tattoo mask and a default block with the tattoo
/// file's other colours only where the mask names a file; else nothing is written on it.
#[test]
fn setup_head_parts_0x006bfcd0_tints_a_kind_h_face_only_with_a_tattoo_mask() {
    let none = model(&[]);
    let setup = setup_head_parts(MODEL_KIND_H, false, &files(), "", "tattoo_mask", &none);
    assert_eq!(setup.masks, [("FaceM1", "tattoo_mask".to_owned())]);
    let mut tattoo = block(500.0);
    tattoo[0][3] = 0.0;
    tattoo[1][3] = 0.0;
    tattoo[8..].fill([1.0; 4]);
    assert_eq!(colours_of(&setup, "FaceM1"), [tattoo]);
    // A mask with no tattoo tint file: the constructor's block.
    let no_file = HeadTintFiles {
        tattoo: None,
        ..files()
    };
    let setup = setup_head_parts(MODEL_KIND_H, false, &no_file, "", "tattoo_mask", &none);
    assert_eq!(colours_of(&setup, "FaceM1"), [TINT_BLOCK_DEFAULT]);
    // No mask: the face keeps its material's own, whatever the tattoo tint file.
    let setup = setup_head_parts(MODEL_KIND_H, false, &files(), "", "", &none);
    assert!(setup.masks.is_empty());
    assert!(colours_of(&setup, "FaceM1").is_empty());
}

/// 0x006C00F1 to 0x006C0185 and 0x006C0319 to 0x006C03AD: without a morph the eyes take the eyes' block and the
/// hair, the beard and the lashes the hair's; the neck takes none. A file not there gives the constructor's block.
#[test]
fn setup_head_parts_0x006bfcd0_gives_the_eyes_their_block_and_hair_beard_and_lashes_the_hairs() {
    let none = model(&[]);
    for kind in [MODEL_KIND_H, MODEL_KIND_P] {
        let setup = setup_head_parts(kind, false, &files(), "", "", &none);
        assert_eq!(colours_of(&setup, "EyesM1"), [block(300.0)], "{kind}");
        for node in ["HairM1", "BeardM1", "LashesM1"] {
            assert_eq!(colours_of(&setup, node), [block(400.0)], "{kind} {node}");
        }
        assert!(colours_of(&setup, "NeckM1").is_empty());
        let setup = setup_head_parts(kind, false, &HeadTintFiles::default(), "", "", &none);
        for node in ["EyesM1", "HairM1", "BeardM1", "LashesM1"] {
            assert_eq!(colours_of(&setup, node), [TINT_BLOCK_DEFAULT], "{kind} {node}");
        }
    }
}

/// 0x006C02F0: a morph-less face of a body of parts takes the body's block, and no mask is set on anything.
#[test]
fn setup_head_parts_0x006bfcd0_gives_a_body_of_parts_face_the_bodys_block() {
    let setup = setup_head_parts(MODEL_KIND_P, false, &files(), "paint_mask", "tattoo_mask", model(&[]));
    assert_eq!(colours_of(&setup, "FaceM1"), [body_block()]);
    assert!(colours_of(&setup, BODY_MESH_NODE).is_empty());
    assert!(setup.masks.is_empty());
    assert_eq!(setup.colours[0].0, "FaceM1");
}

/// 0x006C0245: a body of parts' part blocks take the body's block's skin, with a morph or without; the other kinds
/// hand over an empty list (0x006BFDEE, 0x006BFF3E).
#[test]
fn setup_head_parts_0x006bfcd0_gives_only_a_body_of_parts_the_parts_skin() {
    let has = model(&["mesh1"]);
    for morph in [false, true] {
        let setup = setup_head_parts(MODEL_KIND_P, morph, &files(), "", "", &has);
        assert_eq!(setup.parts_skin, Some(body_block()));
        for kind in [MODEL_KIND_S, MODEL_KIND_W, MODEL_KIND_H] {
            assert_eq!(setup_head_parts(kind, morph, &files(), "", "", &has).parts_skin, None);
        }
    }
}

/// 0x006BFFE9 and 0x006C02AE: a head with a morph is ApplyHeadMorph's (0x006BD700): no head part is written by
/// name.
#[test]
fn setup_head_parts_0x006bfcd0_writes_no_head_part_of_a_head_with_a_morph() {
    let none = model(&[]);
    let setup = setup_head_parts(MODEL_KIND_P, true, &files(), "paint_mask", "tattoo_mask", &none);
    assert!(setup.colours.is_empty());
    assert!(setup.masks.is_empty());
    assert!(setup.built);
    let setup = setup_head_parts(MODEL_KIND_H, true, &files(), "paint_mask", "tattoo_mask", &none);
    assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
    assert_eq!(setup.masks, [(BODY_MESH_NODE, "paint_mask".to_owned())]);
}

/// 0x006BFDD5: a kind that is none of 1, 2, 4 and 8 writes nothing and does not reach the tail.
#[test]
fn setup_head_parts_0x006bfcd0_does_nothing_for_another_kind() {
    let has = model(&["mesh1", "FaceM1"]);
    for kind in [0, 3, 5, 6, 7, 9, 16] {
        let setup = setup_head_parts(kind, false, &files(), "paint_mask", "tattoo_mask", &has);
        assert_eq!(setup, HeadPartsSetup::default(), "{kind}");
        assert!(!setup.built);
    }
}

/// 0x006C041B: the tail, where the model is scaled (0x006A13C0) and its head parts shown or hidden (0x006A6B90), is
/// reached by kinds H and P always and by S and W with a mesh1 node, in any letter case of the node's name as the
/// caller's lookup has it.
#[test]
fn setup_head_parts_0x006bfcd0_reaches_its_tail_for_the_kinds_it_builds() {
    let none = model(&[]);
    for morph in [false, true] {
        assert!(setup_head_parts(MODEL_KIND_H, morph, &HeadTintFiles::default(), "", "", &none).built);
        assert!(setup_head_parts(MODEL_KIND_P, morph, &HeadTintFiles::default(), "", "", &none).built);
    }
    let has = model(&["mesh1"]);
    assert!(setup_head_parts(MODEL_KIND_S, false, &HeadTintFiles::default(), "", "", &has).built);
    assert!(setup_head_parts(MODEL_KIND_W, false, &HeadTintFiles::default(), "", "", &has).built);
    assert!(!setup_head_parts(MODEL_KIND_S, false, &HeadTintFiles::default(), "", "", &none).built);
}

/// 0x00A5D070: a name ending in the numbered suffix is the run of nodes with 1, 2, 3 after its stem, up to the
/// first the model lacks (0x00A5D141, 0x00A5D1AA); another name is that node alone, none where the model lacks it
/// (0x00A5D1D1).
#[test]
fn tint_mask_colour_nodes_0x00a5d070_walks_a_numbered_run_to_its_first_gap() {
    let has = model(&["FaceM1", "FaceM2", "FaceM4", "HairM2", "mesh1", "mesh2"]);
    assert_eq!(tint_mask_colour_nodes("FaceM1", &has), ["FaceM1", "FaceM2"]);
    // A run whose first node the model lacks is empty, whatever comes after.
    assert!(tint_mask_colour_nodes("HairM1", &has).is_empty());
    assert!(tint_mask_colour_nodes("BeardM1", &has).is_empty());
    // The body's mesh is no run.
    assert_eq!(tint_mask_colour_nodes(BODY_MESH_NODE, &has), ["mesh1"]);
    assert!(tint_mask_colour_nodes("mesh3", &has).is_empty());
}

/// The head parts' names each start a run for the colours' call, and the body's mesh does not.
#[test]
fn the_head_parts_names_are_numbered_runs() {
    let all = |_: &str| true;
    for name in HEAD_PART_NAMES {
        let stem = &name[..name.len() - 1];
        let run: Vec<String> = tint_mask_colour_nodes(name, |n| {
            n.strip_prefix(stem).is_some_and(|k| matches!(k, "1" | "2" | "3"))
        });
        assert_eq!(run, [format!("{stem}1"), format!("{stem}2"), format!("{stem}3")]);
    }
    assert_eq!(tint_mask_colour_nodes(BODY_MESH_NODE, all), ["mesh1"]);
}

/// `model_kind_of_row` is GetModelKind (0x007490D0) for a caller that reads the cell: row 0 is kind 1 without the
/// cell being asked (0x00749117).
#[test]
fn model_kind_of_row_0x007490d0_does_not_read_the_cell_for_row_0() {
    assert_eq!(
        model_kind_of_row(0, || panic!("row 0 answers at 0x00749117, before the table")),
        MODEL_KIND_S
    );
    assert_eq!(model_kind_of_row(3, || Some("Hybrid".to_owned())), MODEL_KIND_H);
    assert_eq!(model_kind_of_row(3, || None), 0);
}

/// `BuildAppearanceModel` (0x006C0DE0): the switch asks for head models in its h case (0x006C10E5) and its p case
/// (0x006C11BD) alone; s and w (0x006C101A) load one model with nothing over it, and any other kind loads nothing.
#[test]
fn build_appearance_model_0x006c0de0_only_h_and_p_take_a_head() {
    assert!(build_appearance_model_takes_head(MODEL_KIND_H));
    assert!(build_appearance_model_takes_head(MODEL_KIND_P));
    for kind in [0, MODEL_KIND_S, MODEL_KIND_W, 3, 5, 16] {
        assert!(!build_appearance_model_takes_head(kind), "kind {kind}");
    }
}

/// The kind is `GetModelKind`'s of the appearance row (CALL 0x007490D0 at 0x006C1002): row 0 is s and takes no head
/// whatever its cell, a row of an unknown letter takes none, an h or a p row (in any case) takes one.
#[test]
fn build_appearance_model_0x006c0de0_takes_the_rows_kind() {
    let d = model_types(vec![(0, "p"), (1, "s"), (2, "w"), (3, "H"), (4, "p"), (5, "c")]);
    let takes = |row| build_appearance_model_takes_head(get_model_kind(&d, row));
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6].map(takes),
        [false, false, false, true, true, false, false]
    );
}

/// BuildAppearanceModel (0x006C0DE0) compares the low words of appearance and original
/// (0x006C0E8B) before trying the player save's embedded morph.
#[test]
fn saved_morph_requires_the_original_appearance_word() {
    for (row, original, takes_morph) in [
        (3, Some(3), true),
        (3, None, true),
        (9, Some(3), false),
        (0, Some(3), false),
        (0x1_0003, Some(3), true),
        (0x1_0003, Some(4), false),
    ] {
        assert_eq!(build_appearance_model_takes_player_morph(row, original), takes_morph);
    }
}

/// SetSlotHeraldry (0x00747D90) writes one byte per slot. SaveToStruct (0x00748E90)
/// emits them in slot order and keeps both 0 and 255.
#[test]
fn saved_heraldry_preserves_each_slot_and_replaces_the_last_byte() {
    let mut looks = SlotLooks::default();
    for slot in 0..7 {
        looks.set_slot_heraldry(slot, 20 + slot);
    }
    assert_eq!(looks.saved_heraldry(), [20, 21, 22, 23, 24, 25, 26]);
    for byte in [0, 0xff] {
        looks.set_slot_heraldry(6, byte);
        assert_eq!(looks.saved_heraldry(), [20, 21, 22, 23, 24, 25, byte]);
    }
}

/// Writing one slot's heraldry or material leaves every other slot's values; a slot of 7 or more, compared
/// unsigned, keeps nothing (SetSlotHeraldry 0x00747D94, 0x00747D96; SetSlotMaterialType 0x00747DD4, 0x00747DD6).
#[test]
fn set_slot_heraldry_and_material_change_only_a_kept_slot() {
    let mut looks = SlotLooks::default();
    looks.set_slot_from_item(4, 12, 1, 2, 3); // the chest: appearance slot 0
    let before = looks;
    looks.set_slot_heraldry(3, 9);
    looks.set_slot_material_type(3, 9);
    let mut want = before;
    want.heraldry[3] = Some(9);
    want.material[3] = 9;
    assert_eq!(looks, want);
    for slot in [7, 8, 0x7F, 0x80, NO_SLOT] {
        looks.set_slot_heraldry(slot, 2);
        looks.set_slot_material_type(slot, 2);
        assert_eq!(looks, want, "slot {slot}");
    }
}

/// SetSlotMaterialType (0x00747DD0) and GetSlotMaterialType (0x00747DB0)
/// preserve the full signed value independently for each slot.
#[test]
fn each_slot_keeps_the_last_full_material_id() {
    let mut looks = SlotLooks::default();
    for slot in 0..7 {
        assert_eq!(looks.get_slot_material_type(slot), -1);
        looks.set_slot_material_type(slot, 300 + i32::from(slot));
    }
    for slot in 0..7 {
        assert_eq!(looks.get_slot_material_type(slot), 300 + i32::from(slot));
    }
    for value in [-1, -5, 0x100, i32::MIN, i32::MAX, 0] {
        looks.set_slot_material_type(6, value);
        assert_eq!(looks.get_slot_material_type(6), value);
    }
    looks.set_slot_material_type(0, 5);
    looks.set_slot_material_type(2, 300);
    looks.set_slot_material_type(0, 9);
    assert_eq!([0, 1, 2, 6].map(|s| looks.get_slot_material_type(s)), [9, 301, 300, 0]);
}

/// The jump table at 0x007480D9: main hand 0 to 3, off hand 1 and ranged ammunition 2 to 4, chest 4 to 0, head 5 to
/// 5, boots 6 to 2, gloves 7 to 1, cloak 8 to 6; slot 3 is the table's default case, and above 8 or negative (the
/// unsigned `CMP EAX,8; JA` at 0x007480D4) there is no appearance slot (0x007480F5).
#[test]
fn slot_of_inventory_slot_maps_each_drawn_slot() {
    for (inventory, appearance) in [(0, 3), (1, 4), (2, 4), (4, 0), (5, 5), (6, 2), (7, 1), (8, 6)] {
        assert_eq!(
            slot_of_inventory_slot(inventory),
            appearance,
            "inventory slot {inventory}"
        );
    }
    for inventory in [3, 9, 10, 19, 255, 256, i32::MAX, -1, -2, -256, i32::MIN] {
        assert_eq!(slot_of_inventory_slot(inventory), NO_SLOT, "inventory slot {inventory}");
    }
}

/// SetSlotFromItem (0x00748DA0) stores all four item attributes in the mapped slot.
/// Ranged ammunition replaces the offhand's values in slot 4.
#[test]
fn equipping_items_maps_their_appearance_attributes_to_the_seven_slots() {
    let mut looks = SlotLooks::default();
    for slot in 0..=8u8 {
        looks.set_slot_from_item(
            i32::from(slot),
            40 + u16::from(slot),
            10 + slot,
            20 + slot,
            30 + i32::from(slot),
        );
        if slot == 1 {
            assert_eq!(looks.get_slot_base_item(4), 41);
        }
    }
    assert_eq!(looks.base_item, [44, 47, 46, 40, 42, 45, 48]);
    assert_eq!(looks.variation, [14, 17, 16, 10, 12, 15, 18]);
    assert_eq!(looks.saved_heraldry(), [24, 27, 26, 20, 22, 25, 28]);
    assert_eq!(looks.material, [34, 37, 36, 30, 32, 35, 38]);
}

/// 0x00A66497..0x00A664AA: the lowest set bit of 0 to 19, tried from 0 upward.
#[test]
fn mask_to_slot_answers_the_lowest_set_bit() {
    for bit in 0..20u8 {
        assert_eq!(mask_to_slot(1 << bit), bit, "bit {bit}");
    }
    assert_eq!(mask_to_slot(0b1010), 1);
    assert_eq!(mask_to_slot(0b1_0000_0100), 2);
    assert_eq!(mask_to_slot(0xF_FFFF), 0);
    assert_eq!(mask_to_slot((1 << 19) | (1 << 7)), 7);
}

/// 0x00A664AC: an empty mask has no slot; 0x00A664A7: bits 20 to 31 are never tested, so a mask of those alone has
/// none and they never change the answer for a mask with a set bit below 20.
#[test]
fn mask_to_slot_tests_bits_0_to_19_alone() {
    assert_eq!(NO_SLOT, 0xFF);
    for mask in [0, 0xFFF0_0000, 0x8000_0000] {
        assert_eq!(mask_to_slot(mask), NO_SLOT, "{mask:#x}");
    }
    for bit in 20..32 {
        assert_eq!(mask_to_slot(1 << bit), NO_SLOT, "bit {bit}");
    }
    for bit in 0..20u8 {
        assert_eq!(mask_to_slot(0xFFF0_0000 | (1 << bit)), bit, "bit {bit}");
    }
    assert_eq!(mask_to_slot(u32::MAX), 0);
}

/// As SETITEMHERALDRY (0x0065D7D0) uses it: the mask's slot is an inventory slot, mapped by SlotOfInventorySlot; a
/// mask with no slot, or one whose slot is not drawn (3, or past 8), maps to no appearance slot.
#[test]
fn mask_to_slot_feeds_slot_of_inventory_slot() {
    assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 4))), 0); // the chest
    assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot((1 << 5) | (1 << 4)))), 0);
    assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 2))), 4); // ranged ammunition
    assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 3))), NO_SLOT);
    assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 9))), NO_SLOT);
    assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(0))), NO_SLOT);
}

/// Every slot written from an item, as each drawn inventory slot's equip writes it.
fn worn_looks() -> SlotLooks {
    let mut looks = SlotLooks::default();
    for inventory in 0..=8 {
        looks.set_slot_from_item(inventory, 40 + inventory as u16, 2, 3, 4);
    }
    looks
}

/// Only the slot the inventory slot maps to is cleared: its base item becomes none, 0xFFFF (0x007489E0), its
/// variation 0xFF (0x007489EB), its material -1 (0x007489FE), and its heraldry is written as 0xFF (0x007489F6), a
/// written byte and not the unwritten state, so a save keeps 0xFF for it, even for a slot nothing had written;
/// every other slot stays.
#[test]
fn clear_inventory_slot_clears_only_the_mapped_slot() {
    assert_eq!(
        (NO_BASE_ITEM, NO_VARIATION, CLEARED_HERALDRY, CLEARED_MATERIAL),
        (0xFFFF, 0xFF, 0xFF, -1)
    );
    for (inventory, slot) in [(0, 3), (4, 0), (5, 5), (6, 2), (7, 1), (8, 6)] {
        let mut looks = worn_looks();
        let before = looks;
        looks.clear_inventory_slot(inventory);
        let mut want = before;
        want.base_item[slot] = NO_BASE_ITEM;
        want.variation[slot] = NO_VARIATION;
        want.heraldry[slot] = Some(CLEARED_HERALDRY);
        want.material[slot] = CLEARED_MATERIAL;
        assert_eq!(looks, want, "inventory slot {inventory}");
        assert_eq!(looks.saved_heraldry()[slot], 0xFF, "inventory slot {inventory}");
    }
    let mut fresh = SlotLooks::default();
    fresh.clear_inventory_slot(6); // the boots: appearance slot 2
    assert_eq!(fresh.heraldry[2], Some(CLEARED_HERALDRY));
}

/// An inventory slot with no appearance slot (3, past 8, negative: the JZ at 0x007489D3) changes nothing.
#[test]
fn clear_inventory_slot_without_an_appearance_slot_changes_nothing() {
    for inventory in [3, 9, 19, 255, i32::MAX, -1, i32::MIN] {
        let mut looks = worn_looks();
        let before = looks;
        looks.clear_inventory_slot(inventory);
        assert_eq!(looks, before, "inventory slot {inventory}");
    }
    let mut fresh = SlotLooks::default();
    fresh.clear_inventory_slot(3);
    assert_eq!(fresh, SlotLooks::default());
}

/// The off hand (1) and the ranged ammunition (2) share appearance slot 4: clearing either clears it, whichever
/// wrote it.
#[test]
fn clear_inventory_slot_offhand_and_ammo_share_slot_four() {
    for (written, cleared) in [(1, 2), (2, 1), (1, 1), (2, 2)] {
        let mut looks = SlotLooks::default();
        looks.set_slot_from_item(written, 40, 2, 3, 4);
        looks.clear_inventory_slot(cleared);
        assert_eq!(looks.get_slot_base_item(4), NO_BASE_ITEM, "{written} then {cleared}");
        assert_eq!(looks.get_slot_variation(4), NO_VARIATION, "{written} then {cleared}");
        assert_eq!(looks.heraldry[4], Some(CLEARED_HERALDRY), "{written} then {cleared}");
        assert_eq!(
            looks.get_slot_material_type(4),
            CLEARED_MATERIAL,
            "{written} then {cleared}"
        );
    }
}

/// SetSlotFromItem (0x00748DA0) uses the last body tint with a nonzero mask.
/// Removing war paint (gen_im_spc_dog_pnt_p01, tint 52 and mask 7) restores the
/// creature's own tint (ClearInventorySlot 0x007489C0).
#[test]
fn body_tint_comes_from_the_last_masked_item_or_the_creature() {
    let own = (3, 2);
    let paint = (52, 7);
    let armour = (9, 0);
    let cases: &[(&[_], _)] = &[
        (&[], own),
        (&[armour], own),
        (&[armour, paint], paint),
        (&[paint], paint),
        (&[armour, (8, 0)], own),
        (&[(0, 0), paint], paint),
        (&[paint, (55, 11)], (55, 11)),
        (&[(0, 0)], own),
    ];
    for &(items, expected) in cases {
        assert_eq!(body_tint_with_items(own, items.iter().copied()), expected, "{items:?}");
    }
}

/// ApplyModelScale (0x006A13C0) requires all three apr_base columns.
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

/// While a figure has an animation scale, each clip it plays shall have its translation keys multiplied by that
/// scale, each axis by its own column's value; a clip whose file says to ignore the scale shall play them as they
/// are. [ApplyModelScale 0x006A13C0 to SetAnimationScaleVector 0x0054F7C0; CollectActiveClips 0x008149D0:
/// 0x00814AC6; SampleVector3Track 0x00811A60: 0x00811AFE-0x00811B10]
#[test]
fn a_clips_translation_keys_take_the_figures_scale_unless_the_clip_ignores_it() {
    let row = |c: &str| match c {
        "ModelScaleX" => Some(2.0),
        "ModelScaleY" => Some(3.0),
        "ModelScaleZ" => Some(4.0),
        _ => None,
    };
    let figure = model_scale(row).unwrap();
    assert_eq!(clip_translation_scale(figure, false), [2.0, 3.0, 4.0]);
    assert_eq!(clip_translation_scale(figure, true), [1.0, 1.0, 1.0]);
    // A figure whose row gives no scale plays every clip unscaled.
    assert_eq!(clip_translation_scale(UNIT_ANIMATION_SCALE, false), [1.0, 1.0, 1.0]);
}

/// BuildAppearanceModel (0x006C0DE0) may load the embedded morph only in the
/// original appearance. A shape can still use its own named morph (0x0074A7C0).
#[test]
fn hero_head_morph_in_a_shape_is_only_the_named_morph() {
    for (own, embedded, named, expected) in [
        (true, Some("saved"), None, "saved"),
        (true, None, Some("named"), "named"),
        (false, Some("saved"), None, ""),
        (false, Some("saved"), Some(""), ""),
        (false, Some("saved"), Some("named"), "named"),
    ] {
        let morph = hero_head_morph(
            own,
            embedded.map(str::to_owned),
            named.map(str::to_owned),
            Some(2),
            Some(1),
        );
        assert_eq!(morph, expected);
    }
}

/// BuildAppearanceModel first calls GetHeadMorph(true) (0x0074A7C0). When the
/// named resource loads successfully, the embedded save data is never read.
#[test]
fn a_loaded_named_morph_takes_precedence_over_the_save() {
    let named = "hf_lel000_leliana";
    assert_eq!(
        hero_head_morph(true, Some("saved".into()), Some(named.into()), Some(3), Some(2)),
        named
    );
}

/// GetHeadMorph (0x0074A7C0) skips the resource lookup for an empty name.
/// With no player morph in the save, BuildAppearanceModel (0x006C0DE0) uses HeadModels.
#[test]
fn no_named_or_saved_morph_leaves_the_head_to_the_model() {
    for (race, gender) in [(Some(2), Some(1)), (Some(3), Some(2)), (Some(1), None), (None, Some(1))] {
        for name in [None, Some(String::new())] {
            assert_eq!(hero_head_morph(true, None, name, race, gender), "");
        }
    }
}

/// `CAppearance::SaveToStruct` (0x00748E90): the heraldry list is the seven `GetSlotHeraldry` bytes (0x00748FD2), a
/// slot nothing wrote holding 0xFF (`LoadFromStruct` 0x0074A890); the gore is `GetCreatureGoreLevel`'s (0x00748F24:
/// 0 with the client's gore option off).
#[test]
fn appearance_save_to_struct_0x00748e90_writes_the_slots_heraldry_and_the_gore_the_option_allows() {
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    w.creature_data_mut(c).slot_looks.set_slot_heraldry(3, 5);
    assert_eq!(
        w.creature_data(c).slot_looks.saved_heraldry(),
        [0xFF, 0xFF, 0xFF, 5, 0xFF, 0xFF, 0xFF]
    );
    w.model_state_mut(c).unwrap().gore = 0.75;
    assert_eq!(w.gore_level(c), 0.75);
    w.interface_mut().show_gore = false;
    assert_eq!(w.gore_level(c), 0.0, "the option off: 0");
}

/// `CAppearance::SaveToStruct` (0x00748E90): the head-morph name is written (0x00749003) unless it is "Head_Morph"
/// exactly (the whole-string compare 0x004C0E80 at 0x00748FF2 answers whether the two differ, `JZ` 0x00748FF9).
#[test]
fn appearance_save_to_struct_0x00748e90_writes_every_morph_name_but_head_morph() {
    assert_eq!(saved_morph_name(UNSAVED_MORPH_NAME), None);
    assert_eq!(saved_morph_name("Head_Morph"), None);
    for name in [
        "",
        "dm_camp_bodahn",
        "Head_Morph0",
        "Head_Morp",
        "head_morph",
        "HEAD_MORPH",
    ] {
        assert_eq!(saved_morph_name(name), Some(name));
    }
}

/// The name `CAppearance::SaveToStruct` (0x00748E90) reads at +0x1C8 is as `SetMorphName` (0x00747BA0) stored it:
/// cut before the first '.' where that is past the first character (`JG` at 0x00747BDE), else whole.
#[test]
fn appearance_save_to_struct_0x00748e90_the_name_it_writes_is_cut_at_its_first_dot() {
    assert_eq!(set_morph_name("dm_camp_bodahn.mor"), "dm_camp_bodahn");
    assert_eq!(set_morph_name("a.b.mor"), "a");
    assert_eq!(set_morph_name("dm_camp_bodahn"), "dm_camp_bodahn");
    assert_eq!(set_morph_name(".mor"), ".mor", "a '.' at the start cuts nothing");
    assert_eq!(set_morph_name(""), "");
    // A file named for the unsaved head is kept as that name, and so is not saved.
    assert_eq!(saved_morph_name(set_morph_name("Head_Morph.mor")), None);
}

/// A table of TintFile cells: (table, row, file).
fn tint_cells(cells: &[(i32, i32, &str)]) -> impl Fn(i32, i32) -> Option<String> {
    let cells: Vec<(i32, i32, String)> = cells.iter().map(|(t, r, f)| (*t, *r, f.to_string())).collect();
    move |table, row| {
        cells
            .iter()
            .find(|(t, r, _)| (*t, *r) == (table, row))
            .map(|(_, _, f)| f.clone())
    }
}

/// 0x00749AE4: a material row of 0 is not looked up, whatever row 0 of materialtypes holds.
#[test]
fn a_material_row_of_0_gives_no_tint() {
    let looked = std::cell::Cell::new(false);
    let file = |_: i32, _: i32| {
        looked.set(true);
        Some("t_row0.tnt".to_owned())
    };
    assert_eq!(load_material_type_tint(0, file), None);
    assert!(!looked.get(), "row 0 was looked up");
}

/// 0x00749AF2: any other row, a negative one too, is looked up in materialtypes and its file is the slot's.
#[test]
fn a_material_row_other_than_0_is_looked_up_in_materialtypes() {
    let file = tint_cells(&[
        (MATERIAL_TYPES, 5, "t_iron.tnt"),
        (MATERIAL_TYPES, -3, "t_neg.tnt"),
        (TINT_OVERRIDE, 5, "t_wrong.tnt"),
    ]);
    assert_eq!(load_material_type_tint(5, &file).as_deref(), Some("t_iron.tnt"));
    assert_eq!(load_material_type_tint(-3, &file).as_deref(), Some("t_neg.tnt"));
    assert_eq!(load_material_type_tint(6, &file), None);
}

/// 0x00749A17: a row whose cell is empty gives no tint.
#[test]
fn an_empty_material_cell_gives_no_tint() {
    let file = tint_cells(&[(MATERIAL_TYPES, 5, "")]);
    assert_eq!(load_material_type_tint(5, &file), None);
    assert_eq!(load_slot_tints(5, 0, &file), None);
}

/// LoadSlotTints (0x00749BE0) applies the material's tint first and the override's over it, each copying all
/// colours (CopyColors 0x007481A0): the override's file wins where it has one, the material's stands where it has
/// none.
#[test]
fn a_tint_override_replaces_the_materials_tint() {
    let file = tint_cells(&[
        (MATERIAL_TYPES, 5, "t_iron.tnt"),
        (TINT_OVERRIDE, 7, "t_kcc.tnt"),
        (TINT_OVERRIDE, 8, ""),
    ]);
    assert_eq!(load_slot_tints(5, 7, &file).as_deref(), Some("t_kcc.tnt"));
    assert_eq!(load_slot_tints(0, 7, &file).as_deref(), Some("t_kcc.tnt"));
    assert_eq!(load_slot_tints(5, 0, &file).as_deref(), Some("t_iron.tnt"));
    assert_eq!(load_slot_tints(5, 8, &file).as_deref(), Some("t_iron.tnt"));
    assert_eq!(load_slot_tints(5, 9, &file).as_deref(), Some("t_iron.tnt"));
    assert_eq!(load_slot_tints(0, 0, &file), None);
}

/// 0x00749B14: a tint-override row of 0 is not looked up, whatever row 0 of tint_override holds; the material's
/// tint stands.
#[test]
fn a_tint_override_row_of_0_gives_no_tint() {
    let looked = std::cell::Cell::new(false);
    let file = |table: i32, row: i32| {
        if table == TINT_OVERRIDE {
            looked.set(true);
            return Some("t_row0.tnt".to_owned());
        }
        ((table, row) == (MATERIAL_TYPES, 5)).then(|| "t_iron.tnt".to_owned())
    };
    assert_eq!(load_tint_override(0, file), None);
    assert_eq!(load_slot_tints(5, 0, file).as_deref(), Some("t_iron.tnt"));
    assert!(!looked.get(), "row 0 was looked up");
}

/// 0x00749B22: any other row, a negative one too, is looked up in tint_override and its file is the slot's.
#[test]
fn a_tint_override_row_other_than_0_is_looked_up_in_tint_override() {
    let file = tint_cells(&[
        (TINT_OVERRIDE, 7, "t_kcc.tnt"),
        (TINT_OVERRIDE, -2, "t_neg.tnt"),
        (MATERIAL_TYPES, 7, "t_wrong.tnt"),
        (MATERIAL_TYPES, 5, "t_iron.tnt"),
    ]);
    assert_eq!(load_tint_override(7, &file).as_deref(), Some("t_kcc.tnt"));
    assert_eq!(load_tint_override(-2, &file).as_deref(), Some("t_neg.tnt"));
    assert_eq!(load_tint_override(8, &file), None);
    assert_eq!(load_slot_tints(5, -2, &file).as_deref(), Some("t_neg.tnt"));
}

/// 0x00749A17: an override row whose cell is empty or missing gives nothing, and the material's tint stands.
#[test]
fn an_empty_tint_override_cell_leaves_the_materials_tint() {
    let file = tint_cells(&[(TINT_OVERRIDE, 7, ""), (MATERIAL_TYPES, 5, "t_iron.tnt")]);
    assert_eq!(load_tint_override(7, &file), None);
    assert_eq!(load_tint_override(9, &file), None);
    assert_eq!(load_slot_tints(5, 7, &file).as_deref(), Some("t_iron.tnt"));
    assert_eq!(load_slot_tints(5, 9, &file).as_deref(), Some("t_iron.tnt"));
    assert_eq!(load_slot_tints(0, 7, &file), None);
}

/// 0x00747DB4 and 0x00747DC5: a slot of 7 or more answers 0xFF, whatever the slots hold.
#[test]
fn get_slot_material_type_answers_0xff_for_a_slot_of_seven_or_more() {
    let mut looks = SlotLooks::default();
    looks.set_slot_material_type(7, 5);
    for slot in [7, 8, NO_SLOT, 0x80] {
        assert_eq!(looks.get_slot_material_type(slot), 0xff);
    }
}

/// The material's own mml_vTattooParameters: element i is (i, i, i, i).
fn tattoo_parameters(count: usize) -> Vec<[f32; 4]> {
    (0..count).map(|i| [i as f32; 4]).collect()
}

/// The block's +0x4C, +0x5C, +0x6C and +0x3C, each with distinct components.
const BLOCK: [[f32; 4]; 4] = [
    [0.1, 0.2, 0.3, 0.4],
    [0.5, 0.6, 0.7, 0.8],
    [1.5, 2.5, 3.5, 4.5],
    [5.0, 6.0, 7.0, 8.0],
];

/// ApplyTattooTintParameters: element 1 takes the block's +0x4C whole (0x006AB21B..0x006AB22F), element 2 its +0x5C
/// (0x006AB234..0x006AB248), element 3 its +0x6C (0x006AB24D..0x006AB261) and element 4 its +0x3C, the block's
/// fourth vector here, not a fifth after +0x6C (0x006AB266..0x006AB27A). There is no At(0): element 0, the
/// channels' intensities, keeps the material's value, and no index above 4 is written.
#[test]
fn tattoo_elements_one_to_four_take_the_blocks_vectors() {
    let mut p = tattoo_parameters(7);
    p[0] = [0.25, 0.5, 0.75, 1.0];
    apply_tattoo_tint_parameters(&mut p, BLOCK);
    assert_eq!(p[0], [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(p[1..5], BLOCK);
    assert_eq!(p[5..], [[5.0; 4], [6.0; 4]]);
}

/// The count checks against 1 to 4: an array of 3 gets elements 1 and 2 only, and is not grown; no array or an
/// empty one is left as it is (0x006AB204, 0x006AB20B).
#[test]
fn a_short_tattoo_array_has_only_its_own_elements_written() {
    let mut p = tattoo_parameters(3);
    apply_tattoo_tint_parameters(&mut p, BLOCK);
    assert_eq!(p, vec![[0.0; 4], BLOCK[0], BLOCK[1]]);
    let mut one = vec![[9.0; 4]];
    apply_tattoo_tint_parameters(&mut one, BLOCK);
    assert_eq!(one, vec![[9.0; 4]], "an array of one has nothing written");
    let mut p: Vec<[f32; 4]> = Vec::new();
    apply_tattoo_tint_parameters(&mut p, BLOCK);
}

/// TintFile::Load (0x00749600) fills +0x4C, +0x5C, +0x6C and +0x3C from 0x36B0, 0x36B1, 0x36B2 and 0x36B6
/// (0x00749709, 0x0074973C, 0x0074976F, 0x007497AA): the order the tattoo's elements 1 to 4 take them in.
#[test]
fn the_tattoo_block_vectors_are_labels_14000_14001_14002_14006() {
    assert_eq!(TATTOO_TINT_LABELS, [0x36B0, 0x36B1, 0x36B2, 0x36B6]);
}

/// A slot naming no file keeps TintBlock::TintBlock's (1,1,1,1) (0x00748280): the tattoo's colours are all white.
#[test]
fn an_unnamed_tattoo_slot_gives_white_colours() {
    let mut p = tattoo_parameters(5);
    apply_tattoo_tint_parameters(&mut p, [TINT_BLOCK_DEFAULT_COLOUR; 4]);
    assert_eq!(p[1..], [[1.0; 4]; 4]);
}

/// A model of named nodes with their hidden flags, looked up in any letter case as the model's slot 0x70 does: runs
/// `update_head_part_visibility` over it and answers each node's flag afterwards, and every name the function asked
/// for.
fn head_visibility(nodes: &[(&str, bool)], headless: bool) -> (Vec<(String, bool)>, Vec<String>) {
    let mut model: Vec<(String, bool)> = nodes.iter().map(|&(n, h)| (n.to_owned(), h)).collect();
    let mut asked = Vec::new();
    update_head_part_visibility(headless, |name, hidden| {
        asked.push(name.to_owned());
        match model.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some((_, flag)) => {
                *flag = hidden;
                true
            }
            None => false,
        }
    });
    (model, asked)
}

fn hidden(model: &[(String, bool)], name: &str) -> bool {
    model.iter().find(|(n, _)| n == name).expect("the node").1
}

const OTHER_PARTS: [&str; 5] = ["FaceM1", "EyesM1", "HairM1", "BeardM1", "LashesM1"];

/// 0x006A6CBC, 0x006A6CC3: not headless, the face, eyes, hair, beard and lashes are shown and the neck hidden;
/// headless (0x006A6CAE), the other way round.
#[test]
fn update_head_part_visibility_0x006a6b90_hides_the_neck_alone_when_not_headless() {
    for headless in [false, true] {
        let mut nodes: Vec<(&str, bool)> = OTHER_PARTS.iter().map(|&n| (n, !headless)).collect();
        nodes.push(("NeckM1", headless));
        nodes.push(("NeckM2", headless));
        let (model, _) = head_visibility(&nodes, headless);
        for part in OTHER_PARTS {
            assert_eq!(hidden(&model, part), headless, "{part}");
        }
        assert_eq!(hidden(&model, "NeckM1"), !headless);
        assert_eq!(hidden(&model, "NeckM2"), !headless);
    }
}

/// 0x006A6C5E, 0x006A6C72, 0x006A6C9A: a part's nodes are its name without the last character with 1, 2, ... after
/// it, and the walk stops at the first number the model lacks: FaceM3 after a missing FaceM2 is left as it was.
#[test]
fn update_head_part_visibility_0x006a6b90_stops_a_part_at_its_first_missing_node() {
    let (model, asked) = head_visibility(&[("FaceM1", false), ("FaceM3", false)], true);
    assert!(hidden(&model, "FaceM1"));
    assert!(!hidden(&model, "FaceM3"));
    let face: Vec<&String> = asked.iter().filter(|n| n.starts_with("FaceM")).collect();
    assert_eq!(face, ["FaceM1", "FaceM2"]);
}

/// 0x006A6CE8: a part's walk never goes past node 9; <part>M10 is never asked for nor touched.
#[test]
fn update_head_part_visibility_0x006a6b90_walks_no_further_than_node_9() {
    let names: Vec<String> = (1..=10).map(|n| format!("HairM{n}")).collect();
    let nodes: Vec<(&str, bool)> = names.iter().map(|n| (n.as_str(), false)).collect();
    let (model, asked) = head_visibility(&nodes, true);
    for n in 1..=9 {
        assert!(hidden(&model, &format!("HairM{n}")), "HairM{n}");
    }
    assert!(!hidden(&model, "HairM10"));
    assert!(!asked.iter().any(|n| n == "HairM10"));
}

/// 0x006A6D22: all six parts are walked in order 0 to 5 (HEAD_PART_NAMES), a part the model lacks not ending the
/// others.
#[test]
fn update_head_part_visibility_0x006a6b90_walks_every_part_in_order() {
    let (model, asked) = head_visibility(&[("LashesM1", false)], true);
    assert!(
        hidden(&model, "LashesM1"),
        "the parts before it are missing, the lashes still walked"
    );
    let firsts: Vec<&String> = asked
        .iter()
        .filter(|n| n.ends_with("M1") && *n != HELMET_NODE)
        .collect();
    assert_eq!(firsts, ["FaceM1", "EyesM1", "HairM1", "BeardM1", "NeckM1", "LashesM1"]);
}

/// 0x006A6D32-0x006A6D56: after the head parts, the helmet is hidden when headless and shown when not; a model
/// without it is left as it was.
#[test]
fn update_head_part_visibility_0x006a6b90_hides_the_helmet_only_when_headless() {
    let (model, asked) = head_visibility(&[(HELMET_NODE, false)], true);
    assert!(hidden(&model, HELMET_NODE));
    assert_eq!(
        asked.last().map(String::as_str),
        Some(HELMET_NODE),
        "the helmet comes last"
    );
    let (model, _) = head_visibility(&[(HELMET_NODE, true)], false);
    assert!(!hidden(&model, HELMET_NODE));
    let (model, _) = head_visibility(&[("NeckM1", true)], false);
    assert_eq!(model, [("NeckM1".to_owned(), true)]);
}

/// 0x006A6CC8-0x006A6CCD: each node is given the state it should have, so a node already in that state stays as it
/// is and a second run changes nothing.
#[test]
fn update_head_part_visibility_0x006a6b90_leaves_a_node_already_right_as_it_is() {
    let nodes = [("FaceM1", true), ("NeckM1", false), (HELMET_NODE, true)];
    let (once, _) = head_visibility(&nodes, true);
    assert_eq!(
        once,
        nodes.map(|(n, h)| (n.to_owned(), h)),
        "already headless: nothing changes"
    );
    let flags: Vec<(&str, bool)> = once.iter().map(|(n, h)| (n.as_str(), *h)).collect();
    let (twice, _) = head_visibility(&flags, true);
    assert_eq!(twice, once);
}

/// A world with one creature and, apart, one placeable.
fn decapitation_world() -> (crate::world::World, u32, u32) {
    let mut w = crate::world::World::default();
    let c = w.add(
        crate::world::state::object::ObjectType::Creature,
        "c",
        "c",
        w.module(),
        Vec3::ZERO,
    );
    let p = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "p",
        "p",
        w.module(),
        Vec3::ZERO,
    );
    (w, c, p)
}

/// Runs `on_decapitate_event` over a model of named nodes (looked up in any letter case), answering the event's
/// answer, and the model's flags afterwards.
fn decapitate(w: &mut crate::world::World, c: u32, nodes: &[(&str, bool)]) -> (bool, Vec<(String, bool)>) {
    let mut model: Vec<(String, bool)> = nodes.iter().map(|&(n, h)| (n.to_owned(), h)).collect();
    let answer = on_decapitate_event(w, c, |name, hidden| {
        match model.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some((_, flag)) => {
                *flag = hidden;
                true
            }
            None => false,
        }
    });
    (answer, model)
}

/// 0x006AAC26: the event sets the appearance's byte +0x5D, and it stays set; 0x006AAC3E: the head parts are then
/// updated as headless: face and the rest hidden, the neck stump shown, the helmet hidden; 0x006AAC46: it answers
/// true.
#[test]
fn on_decapitate_event_0x006aac20_shows_the_stump_and_hides_the_head() {
    let (mut w, c, _) = decapitation_world();
    let mut nodes: Vec<(&str, bool)> = OTHER_PARTS.iter().map(|&n| (n, false)).collect();
    nodes.push(("NeckM1", true));
    nodes.push((HELMET_NODE, false));
    let (answer, model) = decapitate(&mut w, c, &nodes);
    assert!(answer);
    assert!(w.creature_data(c).decapitated);
    for part in OTHER_PARTS {
        assert!(hidden(&model, part), "{part}");
    }
    assert!(!hidden(&model, "NeckM1"));
    assert!(hidden(&model, HELMET_NODE));
}

/// A creature already decapitated: the byte stays set and the head ends in the same headless state.
#[test]
fn on_decapitate_event_0x006aac20_again_changes_nothing() {
    let (mut w, c, _) = decapitation_world();
    let nodes = [("FaceM1", false), ("NeckM1", true), (HELMET_NODE, false)];
    let (_, once) = decapitate(&mut w, c, &nodes);
    let flags: Vec<(&str, bool)> = once.iter().map(|(n, h)| (n.as_str(), *h)).collect();
    let (_, twice) = decapitate(&mut w, c, &flags);
    assert_eq!(twice, once);
    assert!(w.creature_data(c).decapitated);
}

/// The event is a creature's (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 0x1C): a placeable is left alone,
/// its nodes untouched.
#[test]
fn on_decapitate_event_0x006aac20_leaves_what_is_not_a_creature() {
    let (mut w, _, p) = decapitation_world();
    on_decapitate_event(&mut w, p, |_, _| {
        panic!("a placeable must not receive any head updates")
    });
}

/// Every node is found by the model's own lookup (slot 0x70, 0x006A6C94, and 0x006A1146 for the helmet), handed the
/// name as the exe spells it: a model whose lookup matches in any letter case has its lower-case nodes walked, each
/// part to its end.
#[test]
fn update_head_part_visibility_0x006a6b90_finds_nodes_in_any_letter_case() {
    let (model, asked) = head_visibility(
        &[
            ("facem1", false),
            ("facem2", false),
            ("neckm1", true),
            ("helmetm1", false),
        ],
        true,
    );
    assert!(hidden(&model, "facem1"));
    assert!(hidden(&model, "facem2"));
    assert!(!hidden(&model, "neckm1"));
    assert!(hidden(&model, "helmetm1"));
    let face: Vec<&str> = asked
        .iter()
        .map(String::as_str)
        .filter(|n| n.starts_with("FaceM"))
        .collect();
    assert_eq!(face, ["FaceM1", "FaceM2", "FaceM3"]);
    assert!(asked.iter().any(|n| n == "NeckM2"));
    assert_eq!(asked.last().map(String::as_str), Some(HELMET_NODE));
}
