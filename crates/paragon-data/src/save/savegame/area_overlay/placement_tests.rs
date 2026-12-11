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

/// The file's area with two stores of the .are's StoreList, `store_a` and `store_b`.
fn area_with_file_stores() -> Area {
    let store = |tag: &str| file_placed(tag, tag, [0.0, 0.0, 0.0]);
    Area {
        stores: vec![store("store_a"), store("store_b")],
        ..file_area()
    }
}

/// `CCArea::ReadStoreList` (0x0067AC00): with a save struct holding SavegameAreaStores (16017, `PUSH 0x3e91` at
/// 0x0067AC62) the stores are the save's alone, in its order (0x0067AD2C), and the .are's StoreList is never read
/// (0x0067AD39 `JMP 0x0067ae2c`).
#[test]
fn read_store_list_0x0067ac00_a_saved_area_takes_the_saves_stores_alone() {
    let mut area = area_with_file_stores();
    let saved = SavedArea {
        whole: true,
        stores: vec![
            SavedStore {
                template: Some("store_b".into()),
                tag: Some("store_b".into()),
                position: Some([4.0, 5.0, 0.0]),
                ..Default::default()
            },
            SavedStore {
                template: Some("store_c".into()),
                tag: Some("store_c".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    let stores: Vec<(&str, Vec3, bool)> = area
        .stores
        .iter()
        .map(|s| (s.tag.as_str(), s.at, s.saved.is_some()))
        .collect();
    assert_eq!(
        stores,
        [
            ("store_b", Vec3::new(4.0, 5.0, 0.0), true),
            ("store_c", Vec3::ZERO, true)
        ]
    );
    // A stores field present but empty still takes the save's branch (the field's BlockRef is not null at
    // 0x0067AC87, the count 0 leaves at 0x0067AC9E `JBE 0x0067ae2c`): the area has no store, none of the .are's.
    let mut area = area_with_file_stores();
    let empty = SavedArea {
        whole: true,
        ..Default::default()
    };
    overlay_area(&mut area, &empty, 1);
    assert!(area.stores.is_empty());
}

/// 0x0067AC00: a save struct without the stores field (0x0067AC87 `JZ 0x0067ad3e`; a save of Paragon's from before
/// its lists were whole, which kept a count) reads the .are's StoreList: the file's stores stay, in their order.
#[test]
fn read_store_list_0x0067ac00_a_struct_without_the_field_reads_the_are_list() {
    let mut area = area_with_file_stores();
    let saved = SavedArea {
        whole: false,
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    let tags: Vec<(&str, bool)> = area
        .stores
        .iter()
        .map(|s| (s.tag.as_str(), s.saved.is_some()))
        .collect();
    assert_eq!(tags, [("store_a", false), ("store_b", false)]);
}
