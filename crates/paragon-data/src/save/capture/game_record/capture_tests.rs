use super::capture;
use crate::save::savegame;
use crate::save::test_support::{add_area, through_das};
use glam::Vec3;
use paragon_core::world::World;
use paragon_formats::save::{Save, SavedArea};

/// A save of the original loaded into the script world and captured again keeps its hero, its party,
/// its backpack and purse, its plots and what the area held (PARAGON_TEST_SAVE names the save).
#[test]
fn a_loaded_save_is_captured_again() {
    for (again, original) in crate::save::roundtrip::captures() {
        eprintln!("{}", original.name);
        check_loaded_save(again, original);
    }
}

fn check_loaded_save(again: Save, original: savegame::SaveFile) {
    let save = original.save;
    let save_party = save.party.as_ref().expect("party");
    let again_hero = again.hero.as_ref().expect("again hero");
    let save_hero = save.hero.as_ref().expect("save hero");
    let again_party = again.party.as_ref().expect("again party");
    assert_eq!(again_hero.id, save_hero.id);
    assert_eq!(
        again_hero.equipment.as_deref().unwrap_or_default().len(),
        save_hero.equipment.as_deref().unwrap_or_default().len()
    );
    assert_eq!(again_hero.stats.len(), save_hero.stats.len());
    let ids = |s: &Save| {
        s.party
            .as_ref()
            .map_or_default(|p| p.pool.iter().filter_map(|m| m.id).collect::<Vec<_>>())
    };
    let (mut a, mut b) = (ids(&again), ids(&save));
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
    assert_eq!(
        again_party.backpack.as_deref().unwrap_or_default().len()
            + again_party.plot_items.as_deref().unwrap_or_default().len(),
        save_party.backpack.as_deref().unwrap_or_default().len()
            + save_party.plot_items.as_deref().unwrap_or_default().len()
    );
    assert_eq!(again_party.money, save_party.money);
    let lit = |s: &Save| {
        s.party
            .as_ref()
            .map_or(0, |p| p.plots.iter().filter(|pl| pl.words != [0; 4]).count())
    };
    assert_eq!(lit(&again), lit(&save));
    assert_eq!(again.campaign.entry_area, save.campaign.entry_area);
    // The hero stands where the save left them, in the campaign's entry and the hero's own record.
    let apart = |a: [f32; 3], b: [f32; 3]| Vec3::from_array(a).distance(Vec3::from_array(b));
    assert!(
        apart(again.campaign.entry_position, save.campaign.entry_position) < 0.01,
        "entry {:?} captured as {:?}",
        save.campaign.entry_position,
        again.campaign.entry_position
    );
    assert!(
        apart(
            again_hero.position.unwrap_or([0.0; 3]),
            save_hero.position.unwrap_or([0.0; 3])
        ) < 0.01,
        "hero {:?} captured as {:?}",
        save_hero.position,
        again_hero.position
    );
    // CRP1 omits area-only fields and encodes absent references as sentinels.
    // Compare the complete hero from both on-disk paths at the same point.
    let over_original = again.write_original(&original.raw.bytes).expect("write over original");
    let read = crate::savegame::parse(&over_original.bytes).expect("read over original");
    let hero = read.hero.as_ref().expect("written hero");
    assert_eq!(read.world_timer, save.world_timer);
    assert_eq!(read.events, again.events);
    assert_eq!(hero.stats, again_hero.stats);
    assert_eq!(hero.effects, again_hero.effects);
    assert_eq!(hero.equipment, again_hero.equipment);
    assert_eq!(hero.talents, again_hero.talents);
    assert_eq!(hero.spells, again_hero.spells);
    assert_eq!(hero.skills, again_hero.skills);
    assert_eq!(hero.morph, save_hero.morph);
    assert_eq!(hero.portrait, save_hero.portrait);
    assert_eq!(through_das(&again).hero, read.hero);
}

/// A world whose party is in the loaded area `tst100ar`, of the list `al_tst` with `tst200ar` (not loaded),
/// captured over `tree`: the areas the save holds.
fn captured_areas(tree: &savegame::SaveTree) -> Vec<SavedArea> {
    let mut world = World::default();
    let area = add_area(&mut world);
    world.set_area_lists([
        ("tst100ar".to_owned(), "al_tst".to_owned()),
        ("tst200ar".to_owned(), "al_tst".to_owned()),
    ]);
    crate::save::test_support::put_party(&mut world, area);
    world.enter(area);
    capture(&world, None, tree, &Default::default(), &|_, _| None)
        .expect("capture")
        .areas
}

/// A struct the tree held for an area, told from a fresh one by a sentinel room index (a fresh one of an empty area
/// has none).
fn stale(tag: &str) -> SavedArea {
    SavedArea {
        tag: tag.into(),
        rooms_viewed: vec![7],
        ..Default::default()
    }
}

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0) replaces only whole-name matches for loaded areas
/// (0x006FB6F1), then adds one fresh record per loaded area (0x006FB985). The unloaded list entry
/// tst200ar gets no new struct. A sentinel room distinguishes carried records from fresh ones.
#[test]
fn prepare_save_structs_replaces_only_loaded_areas() {
    for (before, retained) in [
        (vec![], None),
        (vec!["tst100ar"], None),
        (vec!["tst100ar", "tst300ar"], Some("tst300ar")),
        (vec!["tst100ar_b"], Some("tst100ar_b")),
    ] {
        let mut tree = savegame::SaveTree::default();
        for tag in &before {
            tree.write(stale(tag));
        }
        let areas = captured_areas(&tree);
        let mut actual: Vec<_> = areas
            .iter()
            .map(|a| (a.tag.as_str(), a.rooms_viewed.as_slice()))
            .collect();
        actual.sort_unstable();
        let mut expected = vec![("tst100ar", &[][..])];
        if let Some(tag) = retained {
            expected.push((tag, &[7]));
        }
        assert_eq!(actual, expected, "previous areas {before:?}");
    }
}

/// Unloaded areas keep their saved structs in place (0x006FB3A0). No creature in them is recaptured.
fn check_unloaded_creatures(second_x: f32) {
    use paragon_formats::save::{SavedCommand, SavedCreature};

    let (mut world, area) = crate::save::test_support::party_area();
    world.enter(area);
    let mut unloaded = stale("tst300ar");
    let creature = |x, kind| SavedCreature {
        id: Some(42),
        position: Some([x, 0.0, 0.0]),
        commands: vec![SavedCommand {
            kind,
            ..Default::default()
        }],
        ..Default::default()
    };
    let original = [creature(1.0, 20), creature(second_x, 21)];
    unloaded.creatures = original.to_vec();
    let mut base = crate::save::test_support::hero_save();
    base.areas.push(unloaded);
    let base = std::sync::Arc::new(base);
    let tree = savegame::SaveTree::of(base.clone());
    let saved = capture(&world, Some(&base), &tree, &Default::default(), &|_, _| None).unwrap();
    let kept = &saved.area("tst300ar").unwrap().creatures;
    assert_eq!(base.areas[0].creatures, original);
    assert_eq!(kept, &original);
}

#[test]
fn unloaded_creatures_keep_their_commands_and_positions() {
    check_unloaded_creatures(2.0);
}

#[test]
fn unloaded_creatures_keep_distinct_nearby_positions_for_duplicate_ids() {
    check_unloaded_creatures(1.000_01);
}

/// `PortraitProperties` (0x006A9F10) starts with distance 0.6 and all other settings zero.
/// `CCCreature::SaveToStruct` (0x006B2470) writes all seven fields in the player's CRP1 template.
#[test]
fn a_fresh_hero_saves_the_default_portrait_camera() {
    use crate::save::test_support::{captured, party_area};
    use paragon_formats::save::SavedPortrait;

    let (world, _) = party_area();
    let saved = through_das(&captured(&world));
    assert_eq!(
        saved.hero.unwrap().portrait,
        Some(SavedPortrait {
            pitch: Some(0.0),
            yaw: Some(0.0),
            tint: Some(0.0),
            expression: Some(0.0),
            distance: Some(0.6),
            position_h: Some(0.0),
            position_v: Some(0.0),
        })
    );
}

/// A loaded hero's portrait camera shall survive capture over the save it was loaded from and repeated .das saves:
/// the load puts the save's record on the creature (`CCCreature::LoadFromStruct` 0x006BE980), and every save writes
/// all seven fields from the creature's record, whatever the save loaded from holds (`CCCreature::SaveToStruct`
/// 0x006B2470, CCCreature.cpp:8272). A hero whose save held none of the fields keeps the constructor's record
/// (`PortraitProperties` 0x006A9F10), so that is what its next save writes.
#[test]
fn loaded_hero_portrait_camera_survives_capture_and_das_resave() {
    use paragon_core::world::creature::portrait::load_portrait_properties;
    use paragon_formats::save::SavedPortrait;

    let portrait = SavedPortrait {
        pitch: Some(0.15),
        yaw: Some(-0.25),
        tint: Some(0.4),
        expression: Some(0.75),
        distance: Some(0.62),
        position_h: Some(-0.1),
        position_v: Some(0.2),
    };
    // (the portrait of the save the hero is loaded from, the portrait every save after it shall write)
    for (loaded, expected) in [
        (Some(portrait), Some(portrait)),
        (None, Some(SavedPortrait::CONSTRUCTED)),
    ] {
        let mut world = World::default();
        let area = add_area(&mut world);
        crate::save::test_support::put_party(&mut world, area);
        world.enter(area);

        let mut base = capture(
            &world,
            None,
            &savegame::SaveTree::default(),
            &Default::default(),
            &|_, _| None,
        )
        .expect("fresh capture");
        base.hero.as_mut().unwrap().portrait = loaded;
        if let Some(saved) = &loaded {
            let hero = world.hero();
            load_portrait_properties(&mut world, hero, saved);
        }

        let again = capture(
            &world,
            Some(&base),
            &savegame::SaveTree::default(),
            &Default::default(),
            &|_, _| None,
        )
        .expect("resave capture");
        assert_eq!(again.hero.as_ref().unwrap().portrait, expected);

        // `.das` write over blank and subsequent re-save over that `.das`.
        let blank = paragon_formats::save::blank();
        let first = again.write_original(&blank).expect("first das");
        let loaded_first = crate::savegame::parse(&first.bytes).expect("parse first");
        assert_eq!(loaded_first.hero.as_ref().unwrap().portrait, expected);

        let recaptured = capture(
            &world,
            Some(&loaded_first),
            &savegame::SaveTree::default(),
            &Default::default(),
            &|_, _| None,
        )
        .expect("second capture");
        let second = recaptured.write_original(&first.bytes).expect("second das");
        let loaded_second = crate::savegame::parse(&second.bytes).expect("parse second");
        assert_eq!(loaded_second.hero.as_ref().unwrap().portrait, expected);
    }
}

/// A fresh New Game save (no prior `base` save) must write `campaign.resource` from `ModuleLists::module_name`
/// and `campaign.entry_area_list` from `ModuleLists::current_list` so `.das` saves can be resumed and loaded
/// without failing `savegame::open`'s non-empty campaign check.
#[test]
fn new_game_capture_without_base_writes_campaign_resource_and_area_list() {
    let mut world = World::default();
    let area = add_area(&mut world);
    crate::save::test_support::put_party(&mut world, area);
    world.enter(area);
    world.module_lists_mut().module_name = crate::save::campaign::SINGLE_PLAYER_MODULE.into();
    world.module_lists_mut().current_list = Some("bhm01al_tower".into());

    let captured = capture(
        &world,
        None,
        &savegame::SaveTree::default(),
        &Default::default(),
        &|_, _| None,
    )
    .expect("new game capture");
    assert_eq!(captured.campaign.resource, crate::save::campaign::SINGLE_PLAYER_MODULE);
    assert_eq!(captured.campaign.entry_area_list, "bhm01al_tower");

    let blank = paragon_formats::save::blank();
    let written = captured.write_original(&blank).expect("das write");
    let parsed = crate::savegame::parse(&written.bytes).expect("das parse");
    assert_eq!(parsed.campaign.resource, crate::save::campaign::SINGLE_PLAYER_MODULE);
    assert_eq!(parsed.campaign.entry_area_list, "bhm01al_tower");
}
