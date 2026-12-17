use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::gda::Table;
use crate::gda::tests::{V, table_bytes};
use crate::gff3::Type;
use crate::{gff3, m2da};

const HEADER_SIZE: usize = 56;
const STRUCT_SIZE: usize = 12;
const FIELD_SIZE: usize = 12;
const LABEL_SIZE: usize = 16;

type FieldOf = (&'static str, Type, u32);

fn gff3_file(magic: [u8; 8], structs: &[(u32, Vec<u32>)], fields: &[FieldOf], data: &[u8], lists: &[u8]) -> Vec<u8> {
    let mut labels: Vec<&str> = Vec::new();
    let mut field_bytes = Vec::new();
    for (label, kind, word) in fields {
        let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
            labels.push(*label);
            labels.len() - 1
        });
        field_bytes.extend_from_slice(&(*kind as u32).to_le_bytes());
        field_bytes.extend_from_slice(&(index as u32).to_le_bytes());
        field_bytes.extend_from_slice(&word.to_le_bytes());
    }
    let mut label_bytes = Vec::new();
    for label in &labels {
        let mut padded = [0u8; LABEL_SIZE];
        padded[..label.len()].copy_from_slice(label.as_bytes());
        label_bytes.extend_from_slice(&padded);
    }
    let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
    for (id, of) in structs {
        struct_bytes.extend_from_slice(&id.to_le_bytes());
        let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
        if of.len() != 1 {
            for index in of {
                indices.extend_from_slice(&index.to_le_bytes());
            }
        }
        struct_bytes.extend_from_slice(&word.to_le_bytes());
        struct_bytes.extend_from_slice(&(of.len() as u32).to_le_bytes());
    }
    let parts: [(&[u8], usize); 6] = [
        (struct_bytes.as_slice(), STRUCT_SIZE),
        (field_bytes.as_slice(), FIELD_SIZE),
        (label_bytes.as_slice(), LABEL_SIZE),
        (data, 1),
        (indices.as_slice(), 1),
        (lists, 1),
    ];
    let mut out = magic.to_vec();
    let mut at = HEADER_SIZE;
    for (part, entry) in &parts {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        out.extend_from_slice(&((part.len() / entry) as u32).to_le_bytes());
        at += part.len();
    }
    for (part, _) in &parts {
        out.extend_from_slice(part);
    }
    out
}

fn merged_table(columns: &[&str], rows: &[Vec<V>]) -> m2da::Merged {
    let table = Arc::new(Table::parse(table_bytes(columns, rows)).unwrap());
    let mut merged = m2da::Merged::new("test_");
    merged.add_part(table);
    merged
}

fn push_resref(data: &mut Vec<u8>, s: &str) -> u32 {
    let offset = data.len() as u32;
    data.push(s.len() as u8);
    data.extend_from_slice(s.as_bytes());
    offset
}

fn push_list(lists: &mut Vec<u8>, items: &[u32]) -> u32 {
    let offset = lists.len() as u32;
    lists.extend_from_slice(&(items.len() as u32).to_le_bytes());
    for item in items {
        lists.extend_from_slice(&item.to_le_bytes());
    }
    offset
}

#[test]
fn slot_mapping_and_model_kind_helpers() {
    assert_eq!(slot_of(INVENTORY_MAIN), Some(Slot::Main));
    assert_eq!(slot_of(INVENTORY_OFFHAND), Some(Slot::Offhand));
    assert_eq!(slot_of(INVENTORY_AMMO), Some(Slot::Offhand));
    assert_eq!(slot_of(INVENTORY_CHEST), Some(Slot::Chest));
    assert_eq!(slot_of(INVENTORY_HEAD), Some(Slot::Helmet));
    assert_eq!(slot_of(INVENTORY_BOOTS), Some(Slot::Boots));
    assert_eq!(slot_of(INVENTORY_GLOVES), Some(Slot::Gloves));
    assert_eq!(slot_of(INVENTORY_CLOAK), Some(Slot::Cloak));
    assert_eq!(slot_of(9), None);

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
    let mut data = Vec::new();
    let sword = push_resref(&mut data, "sword");
    let bow = push_resref(&mut data, "bow");
    let chest = push_resref(&mut data, "chest");
    let mut lists = Vec::new();
    // Devera's two backup swords precede her equipped longbow in the same slot list.
    let equipment = push_list(&mut lists, &[2, 3, 4, 5]);
    let bytes = gff3_file(
        *b"UTC V3.2",
        &[
            (0xFFFF_FFFF, vec![0, 1]),
            (0, vec![2]),
            (INVENTORY_CHEST as u32, vec![3]),
            (INVENTORY_MAIN as u32, vec![4, 5]),
            (INVENTORY_OFFHAND as u32, vec![6, 7]),
            (INVENTORY_MAIN as u32, vec![8, 9]),
        ],
        &[
            ("Appearance Data", Type::Struct, 1),
            ("Equip_ItemList", Type::List, equipment),
            ("Appearance_Type", Type::Word, 33),
            ("TemplateResRef", Type::ResRef, chest),
            ("TemplateResRef", Type::ResRef, sword),
            ("SetNumber", Type::Int, 1),
            ("TemplateResRef", Type::ResRef, sword),
            ("SetNumber", Type::Int, 1),
            ("TemplateResRef", Type::ResRef, bow),
            ("SetNumber", Type::Int, 0),
        ],
        &data,
        &lists,
    );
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
    let mut data = Vec::new();
    let morph_off = push_resref(&mut data, "hm_hero.mor");
    let sword_off = push_resref(&mut data, "gen_im_wep_lsw");
    let mut lists = Vec::new();
    let part_list_off = push_list(&mut lists, &[2, 3]);
    let equip_list_off = push_list(&mut lists, &[4]);

    let utc_bytes = gff3_file(
        *b"UTC V3.2",
        &[
            (0xFFFF_FFFF, vec![0, 1]),
            (0, vec![2, 3, 4, 5, 6, 7]),
            (0, vec![8]), // face row
            (2, vec![9]), // hair row
            (INVENTORY_MAIN as u32, vec![10]),
        ],
        &[
            ("Appearance Data", Type::Struct, 1),
            ("Equip_ItemList", Type::List, equip_list_off),
            ("Appearance_Type", Type::Word, 33),
            ("Gender", Type::Byte, 2),
            ("HeadMorph", Type::ResRef, morph_off),
            ("EyesColor", Type::Int, 3),
            ("SkinTint", Type::Int, 1),
            ("PartList", Type::List, part_list_off),
            ("PartVariation", Type::Byte, 4),
            ("PartVariation", Type::Byte, 7),
            ("TemplateResRef", Type::ResRef, sword_off),
        ],
        &data,
        &lists,
    );
    let utc = gff3::File::parse(&utc_bytes).unwrap();
    let tmpl = template_of(&utc).expect("template");
    assert_eq!(tmpl.appearance, 33);
    assert_eq!(tmpl.gender, 2);
    assert_eq!(tmpl.head_morph, "hm_hero.mor");
    assert_eq!(tmpl.eyes_color, 3);
    assert_eq!(tmpl.skin_tint, 1);
    assert_eq!(tmpl.head_rows, [4, NO_ROW, 7, NO_ROW, NO_ROW, NO_ROW]);
    assert_eq!(
        tmpl.equipment,
        vec![Equipped {
            inventory_slot: INVENTORY_MAIN,
            item: "gen_im_wep_lsw".into(),
        }]
    );
    assert!(item_of(&utc).is_none());

    let mut uti_lists = Vec::new();
    let props_off = push_list(&mut uti_lists, &[1]);
    let uti_bytes = gff3_file(
        *b"UTI V3.2",
        &[(0xFFFF_FFFF, vec![0, 1, 2, 3, 4]), (0, vec![5, 6])],
        &[
            ("BaseItem", Type::Int, 10),
            ("ModelVariation", Type::Byte, 5),
            ("Material", Type::Int, 2),
            ("TintOverride", Type::Int, 9),
            ("PropertiesList", Type::List, props_off),
            ("PropertyID", Type::Int, 1001),
            ("PropertyPower", Type::Int, 3),
        ],
        &[],
        &uti_lists,
    );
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
