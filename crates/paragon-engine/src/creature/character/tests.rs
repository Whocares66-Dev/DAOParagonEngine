use paragon_assets::{Index, LookItem, Morph, Resolved};
use paragon_core::game::items::{ItemData, ItemTemplate};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

use super::assemble::{morph_file, resolve_item_model};
use super::morph::{COMPOSED_MORPH_STEM, compose_morph_name};
use super::*;

/// A creature in an area with each `(slot, resref, data)` an item object it has equipped.
fn wearing(items: impl IntoIterator<Item = (i32, &'static str, ItemData)>) -> (World, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), CoreVec3::ZERO);
    let creature = world.add(ObjectType::Creature, "c", "c", area, CoreVec3::ZERO);
    for (slot, resref, data) in items {
        let item = world.add(ObjectType::Item, resref, resref, OBJECT_INVALID, CoreVec3::ZERO);
        world.insert_part(item, data);
        world.holdings_mut(creature).unwrap().equipped.insert(slot, item);
    }
    (world, creature)
}

/// What is worn is the item objects': a save's material over the template's, and ammunition with no template at
/// all.
#[test]
fn worn_items_are_the_item_objects() {
    let worn = [(1, "shield", 6, 2, 50, 47), (2, "", 27, 1, 0, 0)].map(
        |(slot, resref, base_item, variation, material, heraldry)| {
            let template = ItemTemplate {
                base_item,
                variation,
                material,
                heraldry,
                ..ItemTemplate::default()
            };
            (slot, resref, ItemData::of(&template))
        },
    );
    let (world, creature) = wearing(worn);
    let worn = worn_items(&world, creature);
    assert_eq!(
        worn[0],
        LookItem {
            slot: 1,
            template: "shield".into(),
            base_item: 6,
            variation: 2,
            material: 50,
            heraldry: 47,
        }
    );
    assert_eq!(
        (worn[1].slot, worn[1].template.as_str(), worn[1].base_item),
        (2, "", 27)
    );
}

/// Daveth and Devera list their backup melee weapons before their equipped bows.
#[test]
fn starting_archers_show_the_bow_without_the_stored_offhand() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    for (utc, bow) in [
        ("pre100cr_daveth", "gen_im_wep_rng_lbw_lbw"),
        ("den360cr_devera", "gen_im_wep_rng_lbw_sun"),
    ] {
        let look = template_look(&install, utc, None).expect("archer template");
        let weapons: Vec<_> = look
            .equipment
            .iter()
            .filter(|item| matches!(item.slot, 0 | 1))
            .map(|item| (item.slot, item.template.as_str()))
            .collect();
        assert_eq!(weapons, [(0, bow)], "{utc}");
    }
}

/// Live equipment replaces even an active offhand. Alistair starts with a shield
/// that would take the quiver's appearance slot if the two lists were combined (#423).
#[test]
fn a_look_is_the_equipment_not_the_templates_beside_it() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let template = template_look(&install, "gen00fl_alistair", None).expect("his template");
    assert!(
        template.equipment.iter().any(|i| i.slot == 1),
        "the template's own offhand"
    );
    let worn = vec![
        LookItem::of_template(0, "gen_im_wep_rng_lbw_lbw"),
        LookItem {
            base_item: 27,
            ..LookItem::of_template(2, "")
        },
    ];
    let look = template_look(&install, "gen00fl_alistair", Some(worn)).expect("his look");
    let slots: Vec<i32> = look.equipment.iter().map(|i| i.slot).collect();
    assert_eq!(slots, vec![0, 2]);
    let naked = template_look(&install, "gen00fl_alistair", Some(Vec::new())).expect("naked look");
    assert!(
        naked.equipment.is_empty(),
        "live empty equipment must not fall back to template starting gear"
    );
}

#[test]
fn alistair() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let parts = assemble(&install, "gen00fl_alistair").expect("assembled");
    println!("{parts:#?}");
    // lib-agent's reading, checked against Alistair's files: the chest hm_arm_medd, the sword
    // w_lsw_ls03a sheathed on Prop10.
    assert_eq!(parts.skeleton.as_deref(), Some("hm_arm_medd_0"));
    assert!(
        parts
            .weapons
            .iter()
            .any(|w| w.model == "w_lsw_ls03a_0" && w.sheathed == "prop10")
    );
    assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()));
}

#[test]
fn a_missing_item_does_not_restore_the_creatures_starting_armour() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let missing = LookItem::of_template(4, "missing_gear_525");
    let look = template_look(&install, ALISTAIR, Some(vec![missing.clone()])).unwrap();
    assert_eq!(Resolved::resolve_look(&install, &look).unwrap().body[0], "hm_arm_nuda");

    // An existing item can still supply its slot data independently of the template.
    let bytes = install.read("gen_im_arm_cht_med_spl.uti").unwrap();
    let item = paragon_formats::character::item_of(&paragon_formats::gff3::File::parse(&bytes).unwrap()).unwrap();
    let live = LookItem {
        base_item: item.base_item,
        variation: item.variation,
        material: 50,
        ..missing
    };
    let look = template_look(&install, ALISTAIR, Some(vec![live])).unwrap();
    let resolved = Resolved::resolve_look(&install, &look).unwrap();
    assert_eq!(resolved.body[0], "hm_arm_medd");
    assert_eq!(resolved.body_items[0], Some((50, 0)));
}

#[test]
fn alistair_chest_template_failure_reaches_both_assembly_paths() {
    const UTC: &str = "gen00fl_alistair";
    const CHEST: &str = "gen_im_arm_cht_med_spl";
    let (Some(game), Some(shipped)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let docs = std::env::temp_dir().join(format!("paragon-525-chest-{}", std::process::id()));
    let overrides = docs.join("packages/core/override");
    std::fs::create_dir_all(&overrides).unwrap();
    let chest_file = format!("{CHEST}.uti");
    let path = overrides.join(&chest_file);
    let bytes = shipped.read(&chest_file).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let live_chest = overrides.join("live_525_chest.uti");
    std::fs::write(&live_chest, &bytes).unwrap();
    let install = Index::build(&game, Some(&docs), Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    assert_eq!(
        assemble(&install, UTC).unwrap().skeleton.as_deref(),
        Some("hm_arm_medd_0")
    );

    // Loose overrides are read at their current length. An empty file is a successful read.
    // A directory at the indexed path forces an I/O error even when running as root.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let mut look = template_look(&install, UTC, None).unwrap();
    for error in [
        assemble(&install, UTC).unwrap_err(),
        assemble_look(&install, &look, &HeroMorphs::default()).unwrap_err(),
    ] {
        assert!(error.contains("read error") && error.contains(&chest_file), "{error}");
    }

    // The same chest is irrelevant once he has taken it off. Failing to read it
    // must not masquerade as a shapeshift and discard Alistair's morph.
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), CoreVec3::ZERO);
    let stripped = world.add(ObjectType::Creature, UTC, UTC, area, CoreVec3::ZERO);
    world.model_state_mut(stripped).unwrap().appearance = look.appearance;
    let worn = crate::world::level::creature_spawn::creature_look(&install, &world, stripped).unwrap();
    assert!(!look.head_morph.is_empty());
    assert_eq!(worn.head_morph, look.head_morph);
    assert!(worn.equipment.is_empty());

    std::fs::remove_file(&live_chest).unwrap();
    std::fs::create_dir(&live_chest).unwrap();
    let live = vec![LookItem::of_template(4, "live_525_chest")];
    let live = template_look(&install, UTC, Some(live)).unwrap();
    let error = assemble_look(&install, &live, &HeroMorphs::default()).unwrap_err();
    assert!(
        error.contains("read error") && error.contains("live_525_chest.uti"),
        "{error}"
    );

    // A complete read of corrupt bytes is a parse failure with the same resource name.
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, vec![0; bytes.len()]).unwrap();
    let error = assemble(&install, UTC).unwrap_err();
    assert!(error.contains(&chest_file) && !error.contains("read error"), "{error}");
    let error = assemble_look(&install, &look, &HeroMorphs::default()).unwrap_err();
    assert!(error.contains(&chest_file) && !error.contains("read error"), "{error}");

    look.equipment = vec![LookItem::of_template(4, "missing_issue_525_chest")];
    let parts = assemble_look(&install, &look, &HeroMorphs::default()).unwrap();
    assert_eq!(parts.skeleton.as_deref(), Some("hm_arm_nuda_0"));
    assert!(!parts.tints.iter().any(|(_, _, slot)| *slot == Some(0)));

    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        assemble(&install, UTC).unwrap().skeleton.as_deref(),
        Some("hm_arm_medd_0")
    );

    std::fs::remove_dir_all(docs).unwrap();
}

#[test]
fn bare_morph_names() {
    assert_eq!(morph_file("dm_camp_bodahn"), "dm_camp_bodahn.mor");
    assert_eq!(morph_file("hf_bhn100_oriana.mor"), "hf_bhn100_oriana.mor");
    assert_eq!(morph_file("HM_X.MOR"), "HM_X.MOR");
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let parts = assemble(&install, "camp_bodahn").expect("assembled");
    assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()), "{parts:?}");
}

/// A head the sliders made, its one part named.
fn made(part: &str) -> (Morph, Vec<u8>) {
    let morph = Morph {
        parts: vec![part.to_owned()],
        tints: Vec::new(),
        meshes: Vec::new(),
        bones: Vec::new(),
        parameters: Vec::new(),
    };
    (morph, part.as_bytes().to_vec())
}

/// 0x00B1BB38 and the stream at 0x00802F31: the stem, then the count in decimal, nothing between.
#[test]
fn a_made_head_is_named_head_morph_and_its_number() {
    assert_eq!(COMPOSED_MORPH_STEM, "Head_Morph");
    let mut count = 12;
    assert_eq!(compose_morph_name(&mut count), "Head_Morph12");
    let mut morphs = HeroMorphs::default();
    morphs.make_head(Some(made("face_a")));
    let name = morphs.made_head().expect("a made head");
    let number = name.strip_prefix(COMPOSED_MORPH_STEM).expect("the stem");
    assert!(
        !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()),
        "{name}"
    );
}

/// 0x00802F05 to 0x00802F0A: the count is taken before it is raised, from 0, one a head; letting the head go takes
/// no number.
#[test]
fn the_count_starts_at_0_and_no_number_is_used_twice() {
    let mut count = 0;
    let names: Vec<String> = (0..3).map(|_| compose_morph_name(&mut count)).collect();
    assert_eq!(names, ["Head_Morph0", "Head_Morph1", "Head_Morph2"]);
    let mut morphs = HeroMorphs::default();
    morphs.make_head(Some(made("face_a")));
    let first = morphs.made_head().expect("a made head");
    morphs.make_head(None);
    assert_eq!(morphs.made_head(), None);
    morphs.make_head(Some(made("face_b")));
    let second = morphs.made_head().expect("a made head");
    let number = |n: &str| {
        n.strip_prefix(COMPOSED_MORPH_STEM)
            .and_then(|d| d.parse::<u32>().ok())
            .expect("a number")
    };
    assert_eq!(number(&second), number(&first) + 1, "{first} then {second}");
}

/// 0x00802F7F: the head is registered under its name with its parts, and a figure given that name, in any case
/// (0x004C3970 lowercases it), draws it; another name does not.
#[test]
fn a_made_head_is_found_by_its_name_in_any_case() {
    let mut morphs = HeroMorphs::default();
    morphs.make_head(Some(made("face_a")));
    let name = morphs.made_head().expect("a made head");
    let parts = |n: &str| morphs.made_head_morph(n).map(|m| m.parts);
    assert_eq!(parts(&name), Some(vec!["face_a".to_owned()]));
    assert_eq!(parts(&name.to_ascii_lowercase()), Some(vec!["face_a".to_owned()]));
    assert_eq!(parts(&name.to_ascii_uppercase()), Some(vec!["face_a".to_owned()]));
    assert_eq!(parts(&format!("{name}9")), None);
}

/// 0x00802E96 and 0x00802FA7: a newer head takes the place of the one before; the old name draws nothing.
#[test]
fn a_newer_head_replaces_the_one_made_before() {
    let mut morphs = HeroMorphs::default();
    morphs.make_head(Some(made("face_a")));
    let old = morphs.made_head().expect("a made head");
    morphs.make_head(Some(made("face_b")));
    let new = morphs.made_head().expect("a made head");
    assert_ne!(old, new);
    assert!(morphs.made_head_morph(&old).is_none());
    assert_eq!(
        morphs.made_head_morph(&new).map(|m| m.parts),
        Some(vec!["face_b".to_owned()])
    );
}

/// A world whose hero has a race's appearance, so it has looks.
fn world_with_hero() -> World {
    let mut world = World::default();
    let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).expect("a hero");
    world.model_state_mut(hero).unwrap().appearance = 1;
    world
}

/// `CAppearance::ResetHead` 0x0074BAA5: the morph handle is set to none, so the head the sliders made is let go
/// and its name draws nothing.
#[test]
fn reset_head_lets_the_made_head_go() {
    let mut morphs = HeroMorphs::default();
    morphs.make_head(Some(made("face_a")));
    let name = morphs.made_head().expect("a made head");
    morphs.reset_head();
    assert_eq!(morphs.made_head(), None);
    assert!(morphs.made_head_morph(&name).is_none());
}

/// 0x0074BAC5: `SetMorphName(L"")`. The hero's figure no longer takes its head morph from the head made before:
/// with the save's field empty too and no race's preset to stand in (the hero here has no race), its morph name is
/// empty.
#[test]
fn reset_head_empties_the_figures_morph_name() {
    let mut world = world_with_hero();
    let name = {
        let mut morphs = world.ecs_mut().get_resource_or_init::<HeroMorphs>();
        morphs.make_head(Some(made("face_a")));
        morphs.made_head().expect("a made head")
    };
    assert_eq!(hero_look(&world).expect("looks").head_morph, name);
    {
        let mut morphs = world.ecs_mut().get_resource_or_init::<HeroMorphs>();
        morphs.reset_head();
        morphs.clear_player_char_morph();
    }
    let after = hero_look(&world).expect("looks").head_morph;
    assert_eq!(after, "");
}

/// 0x0074BADC to 0x0074BAE8: the head parts' three variations (+0x1A8, +0x1A9, +0x1AA) are 1 after the reset.
#[test]
fn reset_head_leaves_the_three_head_variations_at_1() {
    let mut world = world_with_hero();
    {
        let mut morphs = world.ecs_mut().get_resource_or_init::<HeroMorphs>();
        morphs.make_head(Some(made("face_a")));
        morphs.reset_head();
    }
    let rows = hero_look(&world).expect("looks").head_rows;
    assert_eq!(rows[..3], [1, 1, 1]);
}

/// ResetHead (0x0074BA60) is the paper creature's appearance alone; the save's morph field is
/// ClearPlayerCharMorph's (0x007FEED0, called after it at 0x00739E4F), which in turn leaves the paper creature's
/// head.
#[test]
fn reset_head_and_clear_player_char_morph_each_clear_their_own() {
    let mut morphs = HeroMorphs::default();
    morphs.embed_morph(b"saved".to_vec());
    morphs.make_head(Some(made("face_a")));
    morphs.reset_head();
    assert_eq!(morphs.hero_morph_bytes(), b"saved");
    morphs.make_head(Some(made("face_b")));
    let name = morphs.made_head().expect("a made head");
    morphs.clear_player_char_morph();
    assert!(morphs.hero_morph_bytes().is_empty());
    assert_eq!(morphs.made_head(), Some(name));
}

/// The emptied field answers `HasSavedPlayerMorph` (0x007FEF20, `GetListCount` then `SETNZ` at 0x007FEF69) false,
/// so the creation screen makes the paper creature again (`RebuildPaperCreature` 0x007356F0).
#[test]
fn clear_player_char_morph_leaves_no_saved_head() {
    use paragon_core::game_modes::chargen::gui_char_gen::{has_saved_player_morph, rebuild_paper_creature};
    let mut morphs = HeroMorphs::default();
    morphs.embed_morph(b"saved".to_vec());
    assert!(has_saved_player_morph(Some(morphs.hero_morph_bytes())));
    morphs.clear_player_char_morph();
    assert!(!has_saved_player_morph(Some(morphs.hero_morph_bytes())));
    assert!(rebuild_paper_creature(true, true, || has_saved_player_morph(Some(
        morphs.hero_morph_bytes()
    ))));
}

/// 0x007FEEEC, 0x007FEF06: with nothing saved there is nothing to resize, and the field stays empty.
#[test]
fn clear_player_char_morph_on_an_empty_field_leaves_it_empty() {
    let mut morphs = HeroMorphs::default();
    morphs.embed_morph(Vec::new());
    morphs.clear_player_char_morph();
    assert!(morphs.hero_morph_bytes().is_empty());
}

#[test]
fn full_face_eyes_named() {
    assert_eq!(Resolved::full_face_eyes("cn_eye_glka").as_deref(), Some("cn_eye_glk2a"));
}

#[test]
fn hero_look_uses_creatures_named_morph_for_preset_campaign_heroes() {
    let mut world = world_with_hero();
    let hero = world.hero();
    {
        let c = world.creature_mut(hero).expect("hero creature");
        c.identity.race = 3;
        c.identity.gender = 2;
        c.original_appearance = Some(15);
        c.morph_name = "hf_lel000_leliana".to_owned();
    }
    world.model_state_mut(hero).expect("hero model").appearance = 15;

    // Without CharGen made_head or SavegamePlayerMorph, use the hero's own named morph.
    assert_eq!(hero_look(&world).expect("looks").head_morph, "hf_lel000_leliana");

    // In a shape the scripts gave her the named morph still applies: SETAPPEARANCETYPE (0x00674C80) keeps the
    // appearance's morph name (CopyFrom) and only empties the loaded morph, which GetHeadMorph (0x0074A7C0) loads
    // again by that name, and BuildAppearanceModel (0x006C0DE0) heads a shape of kind H or P from it (PartModelName
    // 0x0074AB40 takes a morph's parts first). This test expected the race's preset here, which no exe path gives: in
    // a shape a hero with no named morph has none, and the shape's own head rows head it (the Fade's spirit form, an
    // arcane horror, was drawn headless under the preset: qa/mage issue 5).
    world.model_state_mut(hero).expect("hero model").appearance = 42;
    assert_eq!(hero_look(&world).expect("looks").head_morph, "hf_lel000_leliana");
    world.creature_mut(hero).expect("hero creature").morph_name =
        paragon_core::animation::character::UNSAVED_MORPH_NAME.to_owned();
    assert_eq!(hero_look(&world).expect("looks").head_morph, "");
    world.creature_mut(hero).expect("hero creature").morph_name = "hf_lel000_leliana".to_owned();
    world.model_state_mut(hero).expect("hero model").appearance = 15;

    // BuildAppearanceModel (0x006C0DE0) loads the named morph first (GetHeadMorph 0x0074A7C0) and reads the save's
    // embedded morph only where that loads none: the unsaved placeholder "Head_Morph" names no morph a load finds.
    {
        let mut morphs = world.ecs_mut().get_resource_or_init::<HeroMorphs>();
        morphs.embed_morph(b"saved".to_vec());
    }
    assert_eq!(hero_look(&world).expect("looks").head_morph, "hf_lel000_leliana");
    world.creature_mut(hero).expect("hero creature").morph_name =
        paragon_core::animation::character::UNSAVED_MORPH_NAME.to_owned();
    assert_eq!(
        hero_look(&world).expect("looks").head_morph,
        super::morph::EMBEDDED_MORPH_NAME
    );

    // With neither the head is the model's own (HeadModels 0x0074B010): no preset, which only the paperdoll's figure
    // takes (GUIPaperdoll::Refresh 0x007B8470).
    world.ecs_mut().resource_mut::<HeroMorphs>().clear_player_char_morph();
    assert_eq!(hero_look(&world).expect("looks").head_morph, "");
}

#[test]
fn lelianas_song_default_player_assembles_leliana_head_morph() {
    let Some(install) = crate::test_support::install_for_campaign("DAO_PRC_LEL") else {
        return;
    };
    if !install.whole("DAO_PRC_LEL") {
        return;
    }
    let mut world = world_with_hero();
    let hero = world.hero();
    assert!(crate::scripting::hero_template_script(
        &mut world,
        &install,
        hero,
        "default_player",
    ));
    let look = hero_look(&world).expect("hero look");
    assert_eq!(look.head_morph, "hf_lel000_leliana");
    let parts = super::assemble_look(&install, &look, &HeroMorphs::default()).expect("assemble Leliana look");
    let head = parts.head.expect("Leliana head morph assembled");
    assert!(
        head.parts.iter().any(|p| !p.is_empty()),
        "expected non-empty head mesh parts for hf_lel000_leliana"
    );
}

/// Alistair's template, which starts him in his armour and sword.
const ALISTAIR: &str = "gen00fl_alistair";

/// Improvement over the exe (#628): a full-face helmet still leaves the eyes alone of the head's models, and names the
/// face it hides, whose hook 5 (Head) the effects attach to. An open helmet hides none.
#[test]
fn a_full_face_helmet_names_the_face_it_hides() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let wearing = |helmet: &str| {
        let worn = vec![LookItem::of_template(5, helmet)];
        let look = template_look(&install, ALISTAIR, Some(worn)).expect("his look");
        assemble_look(&install, &look, &HeroMorphs::default()).expect("assembled")
    };
    let closed = wearing("gen_im_arm_hel_mas_com");
    assert_eq!(closed.head.expect("his head").parts.len(), 1, "the eyes alone");
    let face = closed.hidden_face.expect("the hidden face");
    let bytes = install.read(&format!("{face}.mmh")).expect("the face's model");
    let model = paragon_assets::Model::parse(&bytes).expect("a model");
    assert!(model.nodes().iter().any(|node| node.crust_hook == Some(5)), "{face}");

    let open = wearing("gen_im_arm_hel_mag_app");
    assert!(open.head.expect("his head").parts.len() > 1);
    assert_eq!(open.hidden_face, None);
}

/// An area is drawn from the save before its creature is restored. Its shield
/// should show the same heraldry that SetItemHeraldry put on it before saving.
#[test]
fn a_saved_shield_keeps_its_heraldry_when_the_area_is_drawn() {
    use paragon_formats::save::{SavedCreature, SavedItem};
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut saved = SavedCreature {
        equipment: Some(vec![SavedItem {
            template: Some("gen_im_arm_shd_sml_wdn".into()),
            position: Some([1.0, 0.0, 0.0]),
            heraldry: Some(2),
            ..Default::default()
        }]),
        ..Default::default()
    };
    assert_eq!(saved_look(&install, ALISTAIR, &saved).unwrap().equipment[0].heraldry, 2);
    saved.equipment.as_mut().unwrap()[0].heraldry = Some(1);
    saved.appearance.heraldry = Some(vec![255, 255, 255, 255, 2, 255, 255]);
    let look = saved_look(&install, ALISTAIR, &saved).unwrap();
    let parts = assemble_look(&install, &look, &HeroMorphs::default()).unwrap();
    assert_eq!(parts.weapons[0].heraldry.as_deref(), Some("H_TOGWARENa_0.dds"));
}

/// A creature made has its template's items already (`CCCreature::ReadFields` 0x006C06F0, `LoadEquipItemList`
/// 0x006BCC30), and its appearance's slots are its items' whoever it is (0x006C16E0 -> 0x00748DA0). So one that holds
/// nothing equipped, its gear taken off by a script, shall be drawn in nothing, as a save that keeps it so shall draw
/// it; only a figure with no creature (no holdings) or a save with no equipment list is its template's. Alistair,
/// stripped with the hero in Fort Drakon's cell, stood there in his template's armour and sword.
#[test]
fn a_creature_with_nothing_equipped_is_drawn_in_nothing() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let template = template_look(&install, ALISTAIR, None).expect("his template");
    assert!(!template.equipment.is_empty(), "his template starts him in his gear");
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), CoreVec3::ZERO);
    let stripped = world.add(ObjectType::Creature, ALISTAIR, ALISTAIR, area, CoreVec3::ZERO);
    assert!(world.holdings(stripped).is_some_and(|h| h.equipped.is_empty()));
    let look = crate::world::level::creature_spawn::creature_look(&install, &world, stripped)
        .expect("a creature that holds things is drawn from what it holds");
    assert!(look.equipment.is_empty(), "in nothing, not his template's gear");
    let saved = |equipment| paragon_formats::save::SavedCreature {
        template: Some(ALISTAIR.to_owned()),
        equipment,
        ..Default::default()
    };
    let look = saved_look(&install, ALISTAIR, &saved(Some(Vec::new()))).expect("a save that keeps him in nothing");
    assert!(look.equipment.is_empty(), "drawn in nothing");
    assert!(
        saved_look(&install, ALISTAIR, &saved(None)).is_none(),
        "a save with no equipment list leaves him to his template"
    );
}

/// Builds a synthetic `G2DA` `V0.2` table from column specs `(name, type_code)` (`0` = string, `1` = int) and rows.
fn synthetic_gda(columns: &[(&str, u8)], rows: &[Vec<(&str, i32)>]) -> Vec<u8> {
    use paragon_formats::gda;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};

    let mut w = Writer::new("G2DA", "V0.2");
    let col = w.add_template(
        "colm",
        &[Field::scalar(10001, Type::U32), Field::scalar(10999, Type::U8)],
    );
    let row_fields: Vec<Field> = columns
        .iter()
        .enumerate()
        .map(|(i, &(_, kind))| {
            let label = 10005 + u32::try_from(i).expect("col index");
            Field::scalar(label, if kind == 0 { Type::String } else { Type::S32 })
        })
        .collect();
    let row = w.add_template("rows", &row_fields);
    let root = w.root(
        "gtop",
        &[Field::of_struct(10002, col, LIST), Field::of_struct(10003, row, LIST)],
    );
    for (at, &(name, kind)) in w.structs(root, 10002, columns.len()).into_iter().zip(columns) {
        w.u32(at, 10001, gda::hash(name));
        w.u8(at, 10999, kind);
    }
    for (at, cells) in w.structs(root, 10003, rows.len()).into_iter().zip(rows) {
        for (i, (&(_, kind), &(text, int))) in columns.iter().zip(cells).enumerate() {
            let label = 10005 + u32::try_from(i).expect("col index");
            if kind == 0 {
                w.string(at, label, text);
            } else {
                w.i32(at, label, int);
            }
        }
    }
    w.save()
}

/// `CCItem::LoadModel` (`0x007539B0`): when an equipped item's variation model is missing or fails to resolve in the
/// install index, character assembly falls back to `bitm_base.DefaultModel` (`0xE7779C8C`).
#[test]
fn item_model_falls_back_to_bitm_base_default_model_when_missing() {
    let root = std::env::temp_dir().join(format!("paragon-default-model-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let install = Index::build(&root, None, None).unwrap();
    install.add_virtual_file("test", "w_lsw_real_0.mmh", Vec::new());
    install.add_virtual_file("test", "w_lsw_fallback_0.mmh", Vec::new());

    install.add_virtual_file(
        "test",
        "m2da_base.gda",
        synthetic_gda(
            &[("ID", 1), ("Worksheet", 0)],
            &[
                vec![("", 2), ("apr_base", 0)],
                vec![("", 6), ("bitm_base", 0)],
                vec![("", 30), ("weapon_longsword_variation", 0)],
                vec![("", 91), ("weaponparts", 0)],
                vec![("", 92), ("gender", 0)],
            ],
        ),
    );
    install.add_virtual_file(
        "test",
        "apr_base.gda",
        synthetic_gda(
            &[("ID", 1), ("ModelType", 0), ("ModelName", 0)],
            &[vec![("", 1), ("S", 0), ("c_dummy", 0)]],
        ),
    );
    install.add_virtual_file(
        "test",
        "gender.gda",
        synthetic_gda(&[("ID", 1), ("Gender", 0)], &[vec![("", 1), ("m", 0)]]),
    );
    install.add_virtual_file(
        "test",
        "weaponparts.gda",
        synthetic_gda(
            &[("ID", 1), ("AttachNode", 0), ("WeaponOffset", 1)],
            &[
                vec![("", 1), ("Prop10", 0), ("", 0)],
                vec![("", 2), ("Prop01", 0), ("", 0)],
            ],
        ),
    );
    install.add_virtual_file(
        "test",
        "bitm_base.gda",
        synthetic_gda(
            &[
                ("ID", 1),
                ("Variation_Worksheet", 1),
                ("WearR", 1),
                ("WieldR", 1),
                ("DefaultModel", 0),
            ],
            &[
                vec![("", 2), ("", 30), ("", 1), ("", 2), ("w_lsw_fallback", 0)],
                vec![("", 3), ("", 30), ("", 1), ("", 2), ("", 0)],
            ],
        ),
    );
    install.add_virtual_file(
        "test",
        "weapon_longsword_variation.gda",
        synthetic_gda(
            &[("ID", 1), ("ModelType", 0), ("ModelSubType", 0), ("ModelVariation", 0)],
            &[
                vec![("", 1), ("lsw", 0), ("real", 0), ("", 0)],
                vec![("", 2), ("lsw", 0), ("missing", 0), ("", 0)],
            ],
        ),
    );

    let data = crate::scripting::install_data::InstallData::new(&install, None);
    // Direct helper checks.
    assert_eq!(
        resolve_item_model(&install, &data, "w_lsw_real", Some(2)).as_deref(),
        Some("w_lsw_real_0")
    );
    assert_eq!(
        resolve_item_model(&install, &data, "w_lsw_missing", Some(2)).as_deref(),
        Some("w_lsw_fallback_0")
    );
    assert_eq!(
        resolve_item_model(&install, &data, "", Some(2)).as_deref(),
        Some("w_lsw_fallback_0")
    );
    assert_eq!(resolve_item_model(&install, &data, "w_lsw_missing", Some(3)), None);

    let make_look = |base_item, variation| paragon_assets::Look {
        appearance: 1,
        gender: 1,
        head_morph: String::new(),
        player_form: false,
        hair_color: 0,
        skin_tint: 0,
        eyes_color: 0,
        body_tint: 0,
        body_tint_mask: 0,
        tattoo_tint: 0,
        tattoo: 0,
        head_rows: [0xFF; 6],
        equipment: vec![LookItem {
            base_item,
            variation,
            ..LookItem::of_template(0, "")
        }],
    };

    // Case 1: variation model resolves -> keeps variation model, ignores DefaultModel.
    let no_morphs = HeroMorphs::default();
    let real = assemble_look(&install, &make_look(2, 1), &no_morphs).expect("real weapon");
    assert_eq!(real.weapons.len(), 1);
    assert_eq!(real.weapons[0].model, "w_lsw_real_0");
    assert_eq!(real.weapons[0].item, "", "an item made without a template has no name");

    // Case 2: variation model names a missing .mmh -> falls back to bitm_base.DefaultModel.
    let missing_mmh = assemble_look(&install, &make_look(2, 2), &no_morphs).expect("missing mmh fallback");
    assert_eq!(missing_mmh.weapons.len(), 1);
    assert_eq!(missing_mmh.weapons[0].model, "w_lsw_fallback_0");
    assert_eq!(missing_mmh.weapons[0].sheathed, "prop10");
    assert_eq!(missing_mmh.weapons[0].drawn, "prop01");

    // Case 3: variation row absent (empty variation model name) -> falls back to bitm_base.DefaultModel.
    let missing_var = assemble_look(&install, &make_look(2, 99), &no_morphs).expect("missing variation fallback");
    assert_eq!(missing_var.weapons.len(), 1);
    assert_eq!(missing_var.weapons[0].model, "w_lsw_fallback_0");
    assert_eq!(missing_var.weapons[0].sheathed, "prop10");
    assert_eq!(missing_var.weapons[0].drawn, "prop01");

    // Case 4: base item with empty DefaultModel -> no weapon model emitted.
    let no_default = assemble_look(&install, &make_look(3, 2), &no_morphs).expect("no default");
    assert!(no_default.weapons.is_empty());
}

/// The Keening Blade and the Hero's longsword share a model and its texture. Each is drawn knowing its own item, which
/// its own PBR maps are named after.
#[test]
fn weapons_that_share_a_model_keep_their_own_item() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut look = template_look(&install, ALISTAIR, None).expect("his template");
    let mut wielded = |item: &str| {
        look.equipment = vec![LookItem::of_template(0, item)];
        let weapons = assemble_weapons(&install, &look).unwrap();
        (weapons[0].model.clone(), weapons[0].item.clone())
    };
    let (blade, own) = wielded("GEN_im_wep_mel_lsw_rev");
    let (shared, other) = wielded("gen_im_wep_mel_lsw_hro");
    assert_eq!(blade, shared);
    assert_eq!(
        (own.as_str(), other.as_str()),
        ("gen_im_wep_mel_lsw_rev", "gen_im_wep_mel_lsw_hro")
    );
}

/// Issue #630: `assemble_weapons` resolves a player look's weapons without needing `HeroMorphs` or reading the hero's
/// embedded head morph (`savegame_hero.mor`).
#[test]
fn assemble_weapons_resolves_hero_weapons_without_touching_head_morph() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut look = template_look(&install, ALISTAIR, None).expect("template look");
    look.player_form = true;
    look.head_morph = super::morph::EMBEDDED_MORPH_NAME.to_owned();
    let weapons = assemble_weapons(&install, &look).expect("weapons assembled");
    let full = assemble_look(&install, &look, &HeroMorphs::default()).expect("full look assembled");
    assert!(!weapons.is_empty());
    assert_eq!(weapons.len(), full.weapons.len());
    for (w, f) in weapons.iter().zip(&full.weapons) {
        assert_eq!(
            (&w.model, &w.sheathed, &w.drawn, w.slot, &w.tint, &w.heraldry, &w.item),
            (&f.model, &f.sheathed, &f.drawn, f.slot, &f.tint, &f.heraldry, &f.item),
        );
    }
}
