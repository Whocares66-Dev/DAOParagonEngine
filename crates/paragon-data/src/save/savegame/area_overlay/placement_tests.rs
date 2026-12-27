use super::overlay_area;
use super::placed::placed_of;
use crate::save::area::{Area, Placed};
use crate::save::savegame::SavedObject;
use glam::{Quat, Vec3};
use paragon_formats::save::{SavedArea, SavedCreature, SavedStore, SavedWaypoint};

fn file_placed(template: &str, tag: &str, at: [f32; 3]) -> Placed {
    let mut p = placed_of(
        template.into(),
        tag.into(),
        at,
        Quat::IDENTITY,
        true,
        SavedObject::Waypoint(SavedWaypoint::default()),
    );
    p.saved = None;
    p
}

fn file_trigger(tag: &str, kind: i32, at: [f32; 3]) -> crate::save::area::Trigger {
    crate::save::area::Trigger {
        placed: file_placed(tag, tag, at),
        kind,
        class: paragon_core::world::area::trigger_type_of(kind),
        script: String::new(),
        outline: Vec::new(),
        geometry: Vec::new(),
        reverb: String::new(),
        sounds: Vec::new(),
        music: Default::default(),
        saved_music: None,
    }
}

pub(super) fn file_area() -> Area {
    Area {
        triggers: vec![
            file_trigger("trig_first", -1, [1.0, 1.0, 0.0]),
            file_trigger("trig_third_door", -1, [30.0, -48.0, 0.0]),
            file_trigger("reverb_hall", 4, [0.0, 0.0, 0.0]),
        ],
        waypoints: vec![
            file_placed("wp_kept", "wp_kept", [2.0, 2.0, 0.0]),
            file_placed("wp_gone", "wp_gone", [3.0, 3.0, 0.0]),
        ],
        sounds: vec![paragon_assets::AreaSound {
            event: "file_sound".into(),
            ..Default::default()
        }],
        ..Area::default()
    }
}

/// A saved area's creatures are the save's, keyed as the exe keys them (#438): a save made at importance 1, loaded
/// at the default graphics detail, keeps its detail creatures (`CCArea::ReadCreatureList` 0x00683820), and one
/// saved without a tag takes its TemplateResRef (`CCObject::LoadFromStruct` 0x00698ED0 at 0x00699377), never the
/// tag of the file's creature of that template.
#[test]
fn a_saved_areas_creatures_are_the_saves_tagged_by_their_template() {
    let mut area = Area {
        creatures: vec![file_placed("pre200cr_wolf", "pre200cr_wolf_t11", [0.0; 3])],
        ..Area::default()
    };
    let saved_creature = |template: &str, importance| SavedCreature {
        template: Some(template.into()),
        importance: Some(importance),
        ..Default::default()
    };
    let saved = SavedArea {
        whole: true,
        min_creature_importance: Some(1),
        creatures: vec![
            saved_creature("pre200cr_wolf", 0),
            saved_creature("pre200cr_squirrel", 1),
        ],
        ..Default::default()
    };
    // GraphicsDetailLevel's default, the 3 `CClientOptions::CClientOptions` (0x005E7DD0) stores at 0x005EBE00.
    overlay_area(&mut area, &saved, 3);
    let kept: Vec<(&str, &str)> = area
        .creatures
        .iter()
        .map(|c| (c.tag.as_str(), c.template.as_str()))
        .collect();
    assert_eq!(
        kept,
        [
            ("pre200cr_wolf", "pre200cr_wolf"),
            ("pre200cr_squirrel", "pre200cr_squirrel")
        ]
    );
}

/// The waypoints are the save's, where it left them (`CCArea::ReadWaypointList` 0x0067DE40: the save's branch past
/// 0x0067DE9C and 0x0067DEC7 `JZ 0x0067df9a`, ending 0x0067DF95 `JMP 0x0067e0aa`): one the save lacks is gone, one
/// it moved is where it moved it.
#[test]
fn the_waypoints_are_the_saves() {
    let mut area = file_area();
    let saved = SavedArea {
        whole: true,
        waypoints: vec![SavedWaypoint {
            id: Some(7),
            tag: Some("wp_kept".into()),
            position: Some([9.0, 9.0, 0.0]),
            orientation: Some([0.0, 0.0, 0.0, 1.0]),
            active: Some(true),
            map_note: None,
        }],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    let wps: Vec<(&str, Vec3)> = area.waypoints.iter().map(|w| (w.tag.as_str(), w.at)).collect();
    assert_eq!(wps, [("wp_kept", Vec3::new(9.0, 9.0, 0.0))]);
}

/// CCArea::ReadStoreList (0x0067AC00) uses the .are only when field 16017 is absent.
/// An explicitly empty list removes both stores. Saved stores retain their order and location.
#[test]
fn store_list_distinguishes_absent_empty_and_populated_saves() {
    let moved = Vec3::new(4.0, 5.0, 0.0);
    let saved_stores = vec![
        SavedStore {
            template: Some("store_b".into()),
            tag: Some("store_b".into()),
            position: Some(moved.to_array()),
            ..Default::default()
        },
        SavedStore {
            template: Some("store_c".into()),
            tag: Some("store_c".into()),
            ..Default::default()
        },
    ];
    for (whole, stores, expected) in [
        (
            false,
            vec![],
            vec![("store_a", Vec3::ZERO, false), ("store_b", Vec3::ZERO, false)],
        ),
        (true, vec![], vec![]),
        (
            true,
            saved_stores,
            vec![("store_b", moved, true), ("store_c", Vec3::ZERO, true)],
        ),
    ] {
        let mut area = file_area();
        area.stores = ["store_a", "store_b"].map(|tag| file_placed(tag, tag, [0.0; 3])).into();
        let saved = SavedArea {
            whole,
            stores,
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let actual: Vec<_> = area
            .stores
            .iter()
            .map(|s| (s.tag.as_str(), s.at, s.saved.is_some()))
            .collect();
        assert_eq!(actual, expected, "whole = {whole}");
    }
}

/// `CCTrigger::LoadFromStruct` (`0x0079A7E0`) -> `CCObject::LoadFromStruct` (`0x00698ED0`): a saved trigger with an
/// empty `TemplateResRef` keeps `template` empty rather than copying `tag` into `resref`.
#[test]
fn saved_trigger_keeps_empty_template_empty() {
    let mut area = file_area();
    let saved = SavedArea {
        whole: true,
        triggers: vec![paragon_formats::save::SavedTrigger {
            template: Some(String::new()),
            tag: Some("my_reverb_zone".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    assert_eq!(area.triggers.len(), 1);
    assert_eq!(area.triggers[0].placed.template, "");
    assert_eq!(area.triggers[0].placed.tag, "my_reverb_zone");
}
