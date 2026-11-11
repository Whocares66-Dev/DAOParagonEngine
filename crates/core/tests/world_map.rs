//! The world map's contracts: how `MapObject` and `WorldMap` (0x007C5E30, 0x00701120) match strings and set the secondary
//! map from a save.

mod common;

use paragon_core::{GameMode, MapDef, OBJECT_INVALID, PinDef, World};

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
    w.restore_world_map("wm_a", "wm_b", 2, &[], None);
    assert_eq!((w.interface.world_map.primary, w.interface.world_map.secondary), (a, b));
    w.restore_world_map("wm_a", "nowhere", 2, &[], None);
    assert_eq!(w.interface.world_map.secondary, b);
    let mut fresh = World::default();
    fresh.add_world_maps(vec![map("wm_a", vec![])]);
    fresh.restore_world_map("wm_a", "", 2, &[], None);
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
    w.restore_world_map("wm_a", "wm_b", 2, &[], None);
    assert_eq!(w.interface.world_map.maps[&b].player, b_lot);
}
