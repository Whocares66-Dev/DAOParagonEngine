//! The world map's contracts: how `MapObject` and `WorldMap` (0x007C5E30, 0x00701120) match strings and set the secondary
//! map from a save.

mod common;

use paragon_core::script_commands::SET_WORLD_MAP_LOCATION_STATUS;
use paragon_core::{GameMode, MapDef, OBJECT_INVALID, PinDef, SavedPinDetails, World};

fn pin(tag: &str, area: &str) -> PinDef {
    PinDef {
        tag: tag.into(),
        name: 1,
        tooltip: 2,
        area: area.into(),
        waypoint: String::new(),
        terrain: 0,
        icon: 0,
        state: 2,
        x: 0,
        y: 0,
    }
}

fn map(tag: &str, pins: Vec<PinDef>) -> MapDef {
    MapDef {
        name: format!("{tag}.map"),
        parent: String::new(),
        tag: tag.into(),
        kind: 1,
        pins,
        trails: Vec::new(),
    }
}

/// `MapObject::FindPinByString` 0x007C5E30: the area string is compared by wide-string ==, exactly (0x007C5E8F), so a
/// source tag that differs in case names no pin and the event's source location is empty.
#[test]
fn find_pin_by_string_0x007c5e30_compares_the_area_exactly() {
    let mut w = World::default();
    w.add_world_maps(vec![map(
        "wm_wow",
        vec![pin("p_camp", "Camp"), pin("p_lot", "lot100ar_lothering")],
    )]);
    let wm = w.by_tag("wm_wow", 0).unwrap();
    w.interface.game_mode = GameMode::Gui;
    w.interface.world_map.primary = wm;
    assert!(w.world_map_travel("camp", 1));
    let sent = common::events(&mut w);
    let e = sent.iter().find(|e| e.1 == 91).expect("BEGIN_TRAVEL");
    assert_eq!(
        e.2, OBJECT_INVALID,
        "no pin of area \"camp\": no source pin (Camp is another string)"
    );
}

/// `WorldMap::ApplyLoadedMaps` 0x00701120: a saved secondary tag naming no map leaves the secondary as it was
/// (0x007011B5 calls SetWorldMapSecondary only for a non-null attribute).
#[test]
fn apply_loaded_maps_0x00701120_leaves_the_secondary_for_an_unknown_tag() {
    let mut w = World::default();
    w.add_world_maps(vec![map("wm_a", vec![]), map("wm_b", vec![])]);
    let (a, b) = (w.by_tag("wm_a", 0).unwrap(), w.by_tag("wm_b", 0).unwrap());
    w.restore_world_map("wm_a", "wm_b", 2, &[], None, &SavedPinDetails::default());
    assert_eq!((w.interface.world_map.primary, w.interface.world_map.secondary), (a, b));
    w.restore_world_map("wm_a", "nowhere", 2, &[], None, &SavedPinDetails::default());
    assert_eq!(w.interface.world_map.secondary, b);
    let mut fresh = World::default();
    fresh.add_world_maps(vec![map("wm_a", vec![])]);
    fresh.restore_world_map("wm_a", "", 2, &[], None, &SavedPinDetails::default());
    assert_eq!(fresh.interface.world_map.secondary, OBJECT_INVALID);
}

/// `WorldMap::ApplyLoadedMaps` 0x00701120: setting the secondary refreshes the player pins (SetWorldMapSecondary ->
/// RefreshPlayerPins), so the secondary map's player pin is the pin of the hero's area.
#[test]
fn apply_loaded_maps_0x00701120_refreshes_the_player_pins_after_the_secondary() {
    let (mut w, area) = common::world();
    w.get_mut(area).unwrap().tag = "lot100ar_lothering".into();
    w.add_world_maps(vec![
        map("wm_a", vec![pin("a_camp", "camp")]),
        map("wm_b", vec![pin("b_camp", "camp"), pin("b_lot", "lot100ar_lothering")]),
    ]);
    let b = w.by_tag("wm_b", 0).unwrap();
    let b_lot = w.by_tag("b_lot", 0).unwrap();
    w.restore_world_map("wm_a", "wm_b", 2, &[], None, &SavedPinDetails::default());
    assert_eq!(w.interface.world_map.maps[&b].player, b_lot);
}

fn camp_world() -> (World, u32) {
    let mut w = World::default();
    w.add_world_maps(vec![map("wm_a", vec![pin("p_camp", "camp"), pin("p_far", "far")])]);
    let camp = w.by_tag("p_camp", 0).unwrap();
    (w, camp)
}

/// `WorldMap::ReadFromSave` 0x00701250: the primary attribute is set with FindMapByName's result whatever it is (0x007013A9), so
/// a saved tag naming no map leaves no primary map, and the last pin clicked (0x4197, 0x00701445) is the save's.
#[test]
fn world_map_read_from_save_0x00701250_stores_the_lookup_and_the_last_pin_clicked() {
    let (mut w, _) = camp_world();
    let a = w.by_tag("wm_a", 0).unwrap();
    w.restore_world_map("wm_a", "", 2, &[], None, &SavedPinDetails::default());
    assert_eq!(w.interface.world_map.primary, a);
    let details = SavedPinDetails {
        last_pin_clicked: 5,
        ..Default::default()
    };
    w.restore_world_map("nowhere", "", 2, &[], None, &details);
    assert_eq!(w.interface.world_map.primary, OBJECT_INVALID);
    assert_eq!(w.interface.world_map.last_pin_clicked, 5);
    w.restore_world_map("", "", 2, &[], None, &details);
    assert_eq!(
        w.interface.world_map.primary, OBJECT_INVALID,
        "an empty tag names no map either"
    );
}

/// `MapLocation::LoadFromSave` 0x007F7090: the status (0x4194), the flash (0x4195 == 1, 0x007F71FE) and the name (0x419E, only
/// when its text is non-empty, 0x007F7151) come from the save; the status before (+0xA4) is not written by the load.
#[test]
fn map_location_load_from_save_0x007f7090_restores_flash_and_name_not_the_previous_status() {
    let (mut w, camp) = camp_world();
    let far = w.by_tag("p_far", 0).unwrap();
    let (name_before, far_name) = {
        let pins = &w.interface.world_map.pins;
        (pins[&camp].name, pins[&far].name)
    };
    let pins = vec![
        ("wm_a".to_owned(), "p_camp".to_owned(), 5),
        ("wm_a".to_owned(), "p_far".to_owned(), 5),
    ];
    let details = SavedPinDetails {
        flashing: vec![("wm_a".into(), "p_camp".into())],
        names: vec![("wm_a".into(), "p_camp".into(), 777)],
        last_pin_clicked: 0,
    };
    w.interface.world_map.pins.get_mut(&far).unwrap().flash = true;
    w.restore_world_map("wm_a", "", 2, &pins, None, &details);
    let pins = &w.interface.world_map.pins;
    assert!(pins[&camp].flash, "saved on");
    assert!(
        !pins[&far].flash,
        "a pin saved with its flash off is off, whatever it was"
    );
    assert_eq!((pins[&camp].name, pins[&far].name), (777, far_name));
    assert_ne!(pins[&camp].name, name_before);
    assert_eq!(pins[&camp].status, 5);
    assert_eq!(
        pins[&camp].previous, 2,
        "the made previous status stands: the load sets only the status"
    );
}

/// `MapObject::LoadFromSave` 0x007C7DD0: SetPlayerLocationByArea runs whatever the saved string (0x007C8114), so an empty one
/// names a pin whose area is empty; and the route lists are replaced by what the save has, none when it has none (0x007C7F29
/// empties them before it reads the field).
#[test]
fn map_object_load_from_save_0x007c7dd0_matches_an_empty_area_and_empties_the_routes() {
    let mut w = World::default();
    w.add_world_maps(vec![map("wm_a", vec![pin("p_camp", "camp"), pin("p_none", "")])]);
    let a = w.by_tag("wm_a", 0).unwrap();
    let none = w.by_tag("p_none", 0).unwrap();
    w.restore_world_map_routes(&[("wm_a".into(), "".into(), vec![(1.0, 2.0)], vec![(3.0, 4.0)])]);
    assert_eq!(w.interface.world_map.maps[&a].player, none);
    assert_eq!(w.interface.world_map.maps[&a].before, vec![(1.0, 2.0)]);
    w.restore_world_map_routes(&[("wm_a".into(), "camp".into(), vec![], vec![])]);
    let m = &w.interface.world_map.maps[&a];
    assert!(m.before.is_empty() && m.after.is_empty());
    assert_ne!(m.player, none);
}

/// `SetWorldMapLocationStatus` (0x0066DC90, command 753) with 2 arguments pops no suppress flag (`0066dcd2 CMP argc,2 / JLE`).
#[test]
fn set_world_map_location_status_0x0066dc90_pops_the_flag_only_for_three_arguments() {
    use common::{call, world};
    use paragon_core::Value::{Int as I, Object as O};
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(
        call(&mut w, hero, SET_WORLD_MAP_LOCATION_STATUS, &[O(OBJECT_INVALID), I(1)]),
        []
    );
}

/// `WorldMap::RefreshPlayerPins` 0x00700A90 over `MapObject::SetPlayerLocationByArea` 0x007C5D60: the module's current area's tag
/// (`CCModule::CurrentArea`, +0x180) is compared with each pin's area string by `std::operator==`, so a tag differing in case
/// matches no pin, and the map keeps its old pin.
#[test]
fn refresh_player_pins_0x00700a90_compares_the_current_areas_tag_exactly() {
    let (mut w, area) = common::world();
    w.add_world_maps(vec![map(
        "wm_a",
        vec![pin("a_camp", "camp"), pin("a_lot", "lot100ar_lothering")],
    )]);
    let a = w.by_tag("wm_a", 0).unwrap();
    let a_lot = w.by_tag("a_lot", 0).unwrap();
    w.interface.world_map.primary = a;
    w.get_mut(area).unwrap().tag = "LOT100AR_lothering".into();
    w.refresh_player_pins();
    assert_ne!(w.interface.world_map.maps[&a].player, a_lot);
    w.get_mut(area).unwrap().tag = "lot100ar_lothering".into();
    w.refresh_player_pins();
    assert_eq!(w.interface.world_map.maps[&a].player, a_lot);
}
