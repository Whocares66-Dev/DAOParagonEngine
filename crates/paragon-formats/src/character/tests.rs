use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::gda::Table;
use crate::gda::tests::{V, table_bytes};
use crate::gff3::test_file::Builder;
use crate::{gff3, m2da};

fn merged_table(columns: &[&str], rows: &[Vec<V>]) -> m2da::Merged {
    let table = Arc::new(Table::parse(table_bytes(columns, rows)).unwrap());
    let mut merged = m2da::Merged::new("test_");
    merged.add_part(table);
    merged
}

#[test]
fn slot_mapping_and_model_kind_helpers() {
    // CAppearance::SlotOfInventorySlot (0x007480D0), indexed by the actual Equip_ItemList struct ID.
    for (id, slot) in [
        (0, Some(Slot::Main)),
        (1, Some(Slot::Offhand)),
        (2, Some(Slot::Offhand)), // ranged ammo
        (3, None),
        (4, Some(Slot::Chest)),
        (5, Some(Slot::Helmet)),
        (6, Some(Slot::Boots)),
        (7, Some(Slot::Gloves)),
        (8, Some(Slot::Cloak)),
        (9, None),
    ] {
        assert_eq!(slot_of(id), slot, "inventory slot {id}");
    }

    assert_eq!(model_kind("S"), 1);
    assert_eq!(model_kind("w"), 2);
    assert_eq!(model_kind("H"), 4);
    assert_eq!(model_kind("Parts"), 8);
    assert_eq!(model_kind(""), 0);
    assert_eq!(model_kind("X"), 0);

    assert_eq!(kind_mask("S"), 1);
    assert_eq!(kind_mask("W"), 3);
    assert_eq!(kind_mask("H"), 7);
    assert_eq!(kind_mask("P"), 15);
    assert_eq!(kind_mask(""), 0);

    assert!(can_take_appearance(kind_mask("P"), "S"));
    assert!(can_take_appearance(kind_mask("P"), "P"));
    assert!(!can_take_appearance(kind_mask("S"), "P"));
    assert!(!can_take_appearance(kind_mask("W"), "H"));

    assert_eq!(full_face_eyes("cn_eye_glka"), "cn_eye_glk2a");
    assert_eq!(full_face_eyes("a"), "2a");
    assert_eq!(full_face_eyes(""), "");
}

#[test]
fn template_appearance_uses_only_the_starting_weapon_set() {
    let mut b = Builder::new(*b"UTC ");
    let top = b.add_typed(0xFFFF_FFFF);
    let look = b.add();
    b.word(look, "Appearance_Type", 33);
    b.child(top, "Appearance Data", look);
    let chest = b.add_typed(INVENTORY_CHEST as u32);
    b.resref(chest, "TemplateResRef", "chest");
    // Devera's two backup swords precede her equipped longbow in the same slot list.
    let main_backup = b.add_typed(INVENTORY_MAIN as u32);
    b.resref(main_backup, "TemplateResRef", "sword");
    b.int(main_backup, "SetNumber", 1);
    let off_backup = b.add_typed(INVENTORY_OFFHAND as u32);
    b.resref(off_backup, "TemplateResRef", "sword");
    b.int(off_backup, "SetNumber", 1);
    let bow = b.add_typed(INVENTORY_MAIN as u32);
    b.resref(bow, "TemplateResRef", "bow");
    b.int(bow, "SetNumber", 0);
    b.list(top, "Equip_ItemList", &[chest, main_backup, off_backup, bow]);
    let bytes = b.bytes();
    let utc = gff3::File::parse(&bytes).unwrap();
    let template = template_of(&utc).unwrap();
    assert_eq!(
        template
            .equipment
            .iter()
            .map(|e| (e.inventory_slot, e.item.as_str()))
            .collect::<Vec<_>>(),
        [(INVENTORY_CHEST, "chest"), (INVENTORY_MAIN, "bow")]
    );
}

#[test]
fn reads_utc_template_and_uti_item() {
    let mut b = Builder::new(*b"UTC ");
    let top = b.add_typed(0xFFFF_FFFF);
    let look = b.add();
    b.word(look, "Appearance_Type", 33);
    b.byte(look, "Gender", 2);
    b.resref(look, "HeadMorph", "hm_hero.mor");
    b.int(look, "EyesColor", 3);
    b.int(look, "SkinTint", 1);
    let face = b.add();
    b.byte(face, "PartVariation", 4);
    let hair = b.add_typed(2);
    b.byte(hair, "PartVariation", 7);
    b.list(look, "PartList", &[face, hair]);
    b.child(top, "Appearance Data", look);
    let sword = b.add_typed(INVENTORY_MAIN as u32);
    b.resref(sword, "TemplateResRef", "gen_im_wep_lsw");
    b.list(top, "Equip_ItemList", &[sword]);
    let utc_bytes = b.bytes();
    let utc = gff3::File::parse(&utc_bytes).unwrap();
    let tmpl = template_of(&utc).expect("template");
    assert_eq!(tmpl.appearance, 33);
    assert_eq!(tmpl.gender, 2);
    assert_eq!(tmpl.head_morph, "hm_hero.mor");
    assert_eq!(tmpl.eyes_color, 3);
    assert_eq!(tmpl.skin_tint, 1);
    assert_eq!(tmpl.head_rows, [4, 0xff, 7, 0xff, 0xff, 0xff]);
    assert_eq!(
        tmpl.equipment,
        vec![Equipped {
            inventory_slot: INVENTORY_MAIN,
            item: "gen_im_wep_lsw".into(),
        }]
    );
    assert!(item_of(&utc).is_none());

    let mut b = Builder::new(*b"UTI ");
    let top = b.add_typed(0xFFFF_FFFF);
    b.int(top, "BaseItem", 10);
    b.byte(top, "ModelVariation", 5);
    b.int(top, "Material", 2);
    b.int(top, "TintOverride", 9);
    let prop = b.add();
    b.int(prop, "PropertyID", 1001);
    b.int(prop, "PropertyPower", 3);
    b.list(top, "PropertiesList", &[prop]);
    let uti_bytes = b.bytes();
    let uti = gff3::File::parse(&uti_bytes).unwrap();
    let item = item_of(&uti).expect("item");
    assert_eq!(item.base_item, 10);
    assert_eq!(item.variation, 5);
    assert_eq!(item.material, 2);
    assert_eq!(item.tint_override, 9);
    assert_eq!(item.properties, vec![Property { id: 1001, power: 3 }]);
    assert!(template_of(&uti).is_none());
}

#[test]
fn resolves_humanoid_body_head_weapons_tints_and_effects() {
    let mut tables: HashMap<i64, m2da::Merged> = HashMap::new();
    tables.insert(
        APPEARANCES,
        merged_table(
            &[
                "ID",
                "ModelType",
                "ModelName",
                "ModelRace",
                "ModelGenderOverride",
                "Neck_Model",
                "Head_Worksheet",
                "Eyes_Worksheet",
                "Hair_Worksheet",
                "Beard_Worksheet",
                "WeaponOffset",
            ],
            &[
                vec![
                    V::I(1),
                    V::S("P"),
                    V::S(""),
                    V::S("Human"),
                    V::S(""),
                    V::S("NCK_BasA"),
                    V::I(200),
                    V::I(201),
                    V::I(0),
                    V::I(0),
                    V::F(0.1),
                ],
                vec![
                    V::I(2),
                    V::S("H"),
                    V::S("CN_BDY_HrlA"),
                    V::S("Creature"),
                    V::S("N"),
                    V::S("NCK_HrlA"),
                    V::I(200),
                    V::I(0),
                    V::I(0),
                    V::I(0),
                    V::F(0.0),
                ],
            ],
        ),
    );
    tables.insert(
        GENDERS,
        merged_table(&["ID", "Gender"], &[vec![V::I(1), V::S("M")], vec![V::I(2), V::S("F")]]),
    );
    tables.insert(
        ITEMS,
        merged_table(
            &[
                "ID",
                "Variation_Worksheet",
                "WearR",
                "WieldR",
                "WearL",
                "WieldL",
                "WeaponOffset",
                "SuppressPropertyVFX",
            ],
            &[
                vec![
                    V::I(10),
                    V::I(300),
                    V::I(0),
                    V::I(0),
                    V::I(0),
                    V::I(0),
                    V::F(0.05),
                    V::I(0),
                ],
                vec![
                    V::I(11),
                    V::I(301),
                    V::I(0),
                    V::I(0),
                    V::I(0),
                    V::I(0),
                    V::F(0.0),
                    V::I(0),
                ],
                vec![
                    V::I(12),
                    V::I(302),
                    V::I(1),
                    V::I(2),
                    V::I(0),
                    V::I(0),
                    V::F(0.01),
                    V::I(0),
                ],
            ],
        ),
    );
    tables.insert(
        NAKED_VARIATIONS,
        merged_table(
            &["ID", "ModelType", "ModelSubType", "ModelVariation"],
            &[
                vec![V::I(0), V::S("ARM"), V::S("NKD"), V::S("a")],
                vec![V::I(1), V::S("GLV"), V::S("NKD"), V::S("a")],
                vec![V::I(2), V::S("BOO"), V::S("NKD"), V::S("a")],
            ],
        ),
    );
    tables.insert(
        WEAPON_PARTS,
        merged_table(
            &["ID", "AttachNode", "WeaponOffset"],
            &[
                vec![V::I(1), V::S("Prop10"), V::I(1)],
                vec![V::I(2), V::S("Prop01"), V::I(0)],
            ],
        ),
    );
    tables.insert(
        200,
        merged_table(
            &["ID", "ModelType", "ModelSubType", "ModelVariation"],
            &[vec![V::I(1), V::S("UHM"), V::S("Bas"), V::S("a")]],
        ),
    );
    tables.insert(
        201,
        merged_table(
            &["ID", "ModelType", "ModelSubType", "ModelVariation"],
            &[vec![V::I(2), V::S("EYE"), V::S("Bas"), V::S("a")]],
        ),
    );
    tables.insert(
        300,
        merged_table(
            &["ID", "ModelType", "ModelSubType", "ModelVariation"],
            &[vec![V::I(1), V::S("ARM"), V::S("Med"), V::S("d")]],
        ),
    );
    tables.insert(
        301,
        merged_table(
            &["ID", "ModelType", "ModelSubType", "ModelVariation", "FullFace"],
            &[vec![V::I(1), V::S("HLM"), V::S("Hvy"), V::S("a"), V::I(1)]],
        ),
    );
    tables.insert(
        302,
        merged_table(
            &["ID", "ModelType", "ModelSubType", "ModelVariation"],
            &[vec![V::I(3), V::S("LSW"), V::S("LS03"), V::S("a")]],
        ),
    );
    tables.insert(
        EYE_TINTS,
        merged_table(&["ID", "TintFile"], &[vec![V::I(3), V::S("Blue.tnt")]]),
    );
    tables.insert(
        ITEM_PROPERTIES,
        merged_table(
            &["ID", "IPType", "VFX"],
            &[
                vec![V::I(100), V::I(1), V::I(50)],
                vec![V::I(200), V::I(2), V::I(51)],
                vec![V::I(201), V::I(2), V::I(52)],
            ],
        ),
    );
    tables.insert(
        EFFECTS,
        merged_table(
            &["ID", "Label", "ModelName1", "CrustEffect"],
            &[
                vec![V::I(50), V::S("fire"), V::S("fxe_fire"), V::I(1)],
                vec![V::I(51), V::S("ice_lo"), V::S("fxe_ice1"), V::I(0)],
                vec![V::I(52), V::S("ice_hi"), V::S("fxe_ice2"), V::I(0)],
            ],
        ),
    );

    let mut items_by_name = HashMap::new();
    items_by_name.insert(
        "chest_armor",
        Item {
            base_item: 10,
            variation: 1,
            ..Item::default()
        },
    );
    items_by_name.insert(
        "full_helm",
        Item {
            base_item: 11,
            variation: 1,
            ..Item::default()
        },
    );
    items_by_name.insert(
        "longsword",
        Item {
            base_item: 12,
            variation: 3,
            properties: vec![
                Property { id: 100, power: 1 },
                Property { id: 200, power: 2 },
                Property { id: 201, power: 2 }, // equal power replaces held VFX
            ],
            ..Item::default()
        },
    );

    let mut creature = Template {
        appearance: 1,
        gender: 2,
        eyes_color: 3,
        head_morph: "hf_hero.mor".into(),
        equipment: vec![
            Equipped {
                inventory_slot: INVENTORY_CHEST,
                item: "chest_armor".into(),
            },
            Equipped {
                inventory_slot: INVENTORY_HEAD,
                item: "full_helm".into(),
            },
            Equipped {
                inventory_slot: INVENTORY_MAIN,
                item: "longsword".into(),
            },
        ],
        ..Template::default()
    };
    creature.head_rows[0] = 1;
    creature.head_rows[1] = 2;

    let resolved = resolve(&creature, |name| items_by_name.get(name).cloned(), |id| tables.get(&id)).expect("resolved");

    assert!(resolved.parts);
    assert_eq!(resolved.prefix, "hf");
    assert_eq!(resolved.head_morph, "hf_hero.mor");
    assert_eq!(resolved.tints.eyes, "Blue.tnt");

    // Chest uses equipped item; gloves and boots fall back to naked_variation.
    assert_eq!(resolved.body.len(), 3);
    assert_eq!(resolved.body[0].model, "hf_arm_medd");
    assert!(resolved.body[0].item.is_some());
    assert_eq!(resolved.body[1].model, "hf_glv_nkda");
    assert!(resolved.body[1].item.is_none());
    assert_eq!(resolved.body[2].model, "hf_boo_nkda");
    assert!(resolved.body[2].item.is_none());

    // Full-face helmet hides face, hair, beard, lashes.
    assert_eq!(resolved.head.neck, "hf_nck_basa");
    assert_eq!(resolved.head.face_model, "hf_uhm_basa");
    assert_eq!(resolved.head.eyes_model, "hf_eye_basa");
    assert_eq!(resolved.head.helmet, "hf_hlm_hvya");
    assert!(resolved.head.helmet_item.is_some());
    assert!(resolved.head.full_face);
    assert!(!resolved.head.face);
    assert!(!resolved.head.hair);
    assert!(!resolved.head.beard);
    assert!(!resolved.head.lashes);

    // Female offset: 0.1 * 0.2 + 0.05 (chest) + 0.01 (weapon) = 0.08.
    assert_eq!(resolved.weapons.len(), 1);
    let w = &resolved.weapons[0];
    assert_eq!(w.model, "w_lsw_ls03a");
    assert_eq!(w.sheathed, "Prop10");
    assert_eq!(w.drawn, "Prop01");
    assert!(w.sheathed_offset);
    assert!(!w.drawn_offset);
    assert!((w.offset - 0.08).abs() < 1e-6);

    // Effects: IPType 1 (50) + highest/latest IPType 2 (52).
    assert_eq!(resolved.item_effects.len(), 2);
    assert_eq!(resolved.item_effects[0].property, 100);
    assert_eq!(resolved.item_effects[0].effect.id, 50);
    assert!(resolved.item_effects[0].effect.crust);
    assert_eq!(resolved.item_effects[1].property, 201);
    assert_eq!(resolved.item_effects[1].effect.id, 52);

    // Type H creature: single body model, head of parts, no helmet, no body parts.
    let h_creature = Template {
        appearance: 2,
        gender: 1,
        head_rows: [1, NO_ROW, NO_ROW, NO_ROW, NO_ROW, NO_ROW],
        equipment: vec![Equipped {
            inventory_slot: INVENTORY_HEAD,
            item: "full_helm".into(),
        }],
        ..Template::default()
    };
    let h_resolved = resolve(
        &h_creature,
        |name| items_by_name.get(name).cloned(),
        |id| tables.get(&id),
    )
    .expect("H resolved");
    assert!(!h_resolved.parts);
    assert_eq!(h_resolved.model, "cn_bdy_hrla");
    assert_eq!(h_resolved.prefix, "cn");
    assert!(h_resolved.body.is_empty());
    assert_eq!(h_resolved.head.neck, "cn_nck_hrla");
    assert_eq!(h_resolved.head.face_model, "cn_uhm_basa");
    assert!(h_resolved.head.helmet.is_empty());
    assert!(h_resolved.head.hair);
}
