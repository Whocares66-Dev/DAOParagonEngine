use super::capture;
use crate::save::savegame;
use crate::save::test_support::{add_area, through_das};
use glam::Vec3;
use paragon_core::game::party::selection;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{Save, SavedArea};

/// A save of the original loaded into the script world and captured again keeps its hero, its party,
/// its backpack and purse, its plots and what the area held (PARAGON_TEST_SAVE names the save).
#[test]
fn a_loaded_save_is_captured_again() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    let Ok(name) = std::env::var("PARAGON_TEST_SAVE") else {
        return;
    };
    let Ok(savegame::SaveFile { save, .. }) = savegame::open(&name, |_| {}) else {
        return;
    };
    let install = std::sync::Arc::new(
        paragon_assets::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index"),
    );
    let (talks, _) = crate::talk_tables::Talks::new(install.clone());
    let mut world = crate::save::test_support::world_from_save(&game, &install, &talks, &save);
    // The area as the host makes it: the hero in it, and the objects of the saved area as saved.
    let area = world.add(
        ObjectType::Area,
        &save.campaign.entry_area,
        &save.campaign.entry_area,
        2,
        paragon_core::math::Vec3::ZERO,
    );
    crate::save::test_support::put_party(&mut world, area);
    // The load's later steps: the saved events taken back, the saved selection applied (core's `save::game_load`).
    world.place_party_after_load(area, |_| {});
    // The selection and the leader, as the host restores them (savegame.rs).
    let known = |id: u32| if world.get(id).is_some() { id } else { world.hero() };
    let save_party = save.party.as_ref().expect("party");
    let (selected, leader) = (known(save_party.selected), known(save_party.leader.unwrap_or(u32::MAX)));
    selection::restore_selected(&mut world, selected, leader);
    let again = capture(
        &world,
        Some(&save),
        &savegame::SaveTree::of(save.clone()),
        &Default::default(),
        &|_, _| None,
    )
    .expect("capture");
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
    // And through `.das`.
    assert_eq!(through_das(&again).hero, again.hero);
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

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a loaded area the save already holds has its old struct removed
/// (`RemoveListElement` on a name match, 0x006FB6FF and 0x006FB784) and one fresh struct of its name added
/// (0x006FB985): the save holds that name once, the struct written now.
#[test]
fn prepare_save_structs_0x006fb3a0_replaces_a_loaded_areas_old_struct() {
    let mut tree = savegame::SaveTree::default();
    tree.write(stale("tst100ar"));
    let areas = captured_areas(&tree);
    let of_name: Vec<&SavedArea> = areas
        .iter()
        .filter(|a| a.tag.eq_ignore_ascii_case("tst100ar"))
        .collect();
    assert_eq!(of_name.len(), 1);
    assert!(of_name[0].rooms_viewed.is_empty());
}

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a loaded area the save does not hold yet gets a struct of its own
/// (the list grown at 0x006FB817, the name set at 0x006FB985).
#[test]
fn prepare_save_structs_0x006fb3a0_adds_a_struct_for_a_loaded_area_new_to_the_save() {
    let areas = captured_areas(&savegame::SaveTree::default());
    assert_eq!(
        areas.iter().filter(|a| a.tag.eq_ignore_ascii_case("tst100ar")).count(),
        1
    );
}

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): only the names of loaded areas are matched for removal (pushed
/// where `GetAreaById` answers an area, 0x006FB4D6), so an area the save holds that is not loaded keeps its struct
/// as it was.
#[test]
fn prepare_save_structs_0x006fb3a0_keeps_an_unloaded_areas_struct() {
    let mut tree = savegame::SaveTree::default();
    tree.write(stale("tst100ar"));
    tree.write(stale("tst300ar"));
    let areas = captured_areas(&tree);
    let kept: Vec<&SavedArea> = areas
        .iter()
        .filter(|a| a.tag.eq_ignore_ascii_case("tst300ar"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].rooms_viewed, [7]);
}

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): an entry of the list whose area is not loaded (`GetAreaById`
/// null, 0x006FB4D6 and 0x006FB8A1) adds no struct.
#[test]
fn prepare_save_structs_0x006fb3a0_adds_nothing_for_an_unloaded_entry() {
    let areas = captured_areas(&savegame::SaveTree::default());
    assert!(!areas.iter().any(|a| a.tag.eq_ignore_ascii_case("tst200ar")));
}

/// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): an area is matched by its name as a whole (`operator==` on the
/// struct's field 1, 0x006FB6F1), so a struct of another area whose name only begins the same is kept.
#[test]
fn prepare_save_structs_0x006fb3a0_matches_the_whole_name() {
    let mut tree = savegame::SaveTree::default();
    tree.write(stale("tst100ar_b"));
    let areas = captured_areas(&tree);
    assert_eq!(areas.iter().filter(|a| a.tag == "tst100ar").count(), 1);
    assert!(areas.iter().any(|a| a.tag == "tst100ar_b" && a.rooms_viewed == [7]));
}

#[test]
fn an_unloaded_area_from_a_loaded_save_keeps_commands_and_matches_the_first_duplicate_pose() {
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
    unloaded.creatures = vec![creature(1.0, 20), creature(1.000_01, 21)];
    let mut base = crate::save::test_support::hero_save();
    base.areas.push(unloaded);
    let base = std::sync::Arc::new(base);
    let tree = savegame::SaveTree::of(base.clone());
    let saved = capture(&world, Some(&base), &tree, &Default::default(), &|_, _| None).unwrap();
    let kept = &saved.area("tst300ar").unwrap().creatures;
    assert_eq!(kept, &[creature(1.0, 20), creature(1.0, 21)]);
    assert_eq!(base.areas[0].creatures[1], creature(1.000_01, 21));
}

/// A loaded hero's portrait camera (`SavegamePlayerPortrait*`) rides along through `capture` into `.das`
/// re-saves (including subsequent re-saves over an existing `.das`), while a fresh capture without a base
/// leaves it `None`.
#[test]
fn loaded_hero_portrait_camera_survives_capture_and_das_resave() {
    use paragon_formats::save::SavedPortrait;

    let mut world = World::default();
    let area = add_area(&mut world);
    crate::save::test_support::put_party(&mut world, area);
    world.enter(area);

    let fresh = capture(
        &world,
        None,
        &savegame::SaveTree::default(),
        &Default::default(),
        &|_, _| None,
    )
    .expect("fresh capture");
    assert_eq!(fresh.hero.as_ref().unwrap().portrait, None);

    let portrait = SavedPortrait {
        pitch: Some(0.15),
        yaw: Some(-0.25),
        tint: Some(0.4),
        expression: Some(0.75),
        distance: Some(0.62),
        position_h: Some(-0.1),
        position_v: Some(0.2),
    };
    let mut base = fresh;
    base.hero.as_mut().unwrap().portrait = Some(portrait);

    let again = capture(
        &world,
        Some(&base),
        &savegame::SaveTree::default(),
        &Default::default(),
        &|_, _| None,
    )
    .expect("resave capture");
    assert_eq!(again.hero.as_ref().unwrap().portrait, Some(portrait));

    // `.das` write over blank and subsequent re-save over that `.das`.
    let blank = paragon_formats::save::blank();
    let first = again.write_original(&blank).expect("first das");
    let loaded_first = crate::savegame::parse(&first.bytes).expect("parse first");
    assert_eq!(loaded_first.hero.as_ref().unwrap().portrait, Some(portrait));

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
    assert_eq!(loaded_second.hero.as_ref().unwrap().portrait, Some(portrait));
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
