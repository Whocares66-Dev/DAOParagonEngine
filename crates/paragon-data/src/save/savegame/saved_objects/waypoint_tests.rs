use super::*;

/// A saved waypoint made and loaded as the area's load does it: `add_waypoint`, its note set, then its record
/// applied (`CCWayPoint::Load` 0x007C4520 from `CCArea::ReadWaypointList` 0x0067DE40).
fn waypoint_loaded(saved: SavedWaypoint) -> (World, u32) {
    let mut world = World::default();
    let module = world.module();
    let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
    let id = paragon_core::world::area::add_waypoint(
        &mut world,
        area,
        saved.id,
        saved.tag.as_deref().unwrap_or(""),
        "",
        paragon_core::math::Vec3::from_array(saved.position.unwrap_or([0.0; 3])),
        saved.active.unwrap_or(false),
        paragon_core::math::Quat::IDENTITY,
    );
    crate::save::map_notes::set_saved_map_note(world.waypoint_mut(id), saved.map_note.as_ref());
    apply_saved(&mut functions(&mut world), id, &SavedObject::Waypoint(saved), None);
    (world, id)
}

fn note(enabled: bool) -> paragon_formats::save::SavedMapNote {
    paragon_formats::save::SavedMapNote {
        enabled,
        kind: 4,
        text: Some(1234),
        text_string: String::new(),
    }
}

/// `CCWayPoint::Load` (0x007C4520): HasMapNote (0x4146) set, the note's enabled byte (0x4147), its type (0x4149)
/// and its text (0x414A) are the waypoint's.
#[test]
fn load_0x007c4520_a_saved_map_note_is_the_waypoints() {
    let (world, id) = waypoint_loaded(SavedWaypoint {
        id: Some(300),
        tag: Some("wp".into()),
        active: Some(true),
        map_note: Some(note(true)),
        ..Default::default()
    });
    let n = &world.waypoint(id).unwrap().map_note;
    assert_eq!((n.has, n.enabled, n.kind, n.text), (true, true, 4, Some(1234)));
}

/// 0x007C46FD `MOVZX EDX, AL` stored at 0x007C470C: a note saved disabled is loaded disabled.
#[test]
fn load_0x007c4520_a_note_saved_disabled_stays_disabled() {
    let (world, id) = waypoint_loaded(SavedWaypoint {
        id: Some(300),
        tag: Some("wp".into()),
        map_note: Some(note(false)),
        ..Default::default()
    });
    let n = &world.waypoint(id).unwrap().map_note;
    assert_eq!((n.has, n.enabled), (true, false));
    assert_eq!(
        crate::save::map_notes::saved_map_note_of(world.waypoint(id)),
        Some(note(false))
    );
}

/// 0x007C46E1 `JZ 0x007c483a`: HasMapNote zero is no note, the rest unread.
#[test]
fn load_0x007c4520_no_map_note_leaves_none() {
    let (world, id) = waypoint_loaded(SavedWaypoint {
        id: Some(300),
        tag: Some("wp".into()),
        map_note: None,
        ..Default::default()
    });
    assert_eq!(crate::save::map_notes::saved_map_note_of(world.waypoint(id)), None);
    assert_eq!(
        world.waypoint(id).unwrap().map_note,
        paragon_core::world::objects::waypoint::MapNote::default(),
        "the note as made: none, the rest unread"
    );
}

/// SaveToStruct (0x007C3C30) writes +0x440, +0x444, +0x448 and the text, Load reads them back: a note a script
/// disabled comes back disabled after a save and a load.
#[test]
fn load_0x007c4520_a_note_comes_back_as_it_was_left() {
    let (mut world, id) = waypoint_loaded(SavedWaypoint {
        id: Some(300),
        tag: Some("wp".into()),
        map_note: Some(note(true)),
        ..Default::default()
    });
    // SetMapPinState's change of the enabled flag (+0x444).
    world.waypoint_mut(id).unwrap().map_note.enabled = false;
    let kept = crate::save::map_notes::saved_map_note_of(world.waypoint(id));
    assert_eq!(kept, Some(note(false)));
    let (world, id) = waypoint_loaded(SavedWaypoint {
        id: Some(300),
        tag: Some("wp".into()),
        map_note: kept,
        ..Default::default()
    });
    assert_eq!(
        crate::save::map_notes::saved_map_note_of(world.waypoint(id)),
        Some(note(false))
    );
}

/// SetNamedSlot (0x00602650 at 0x007C4859), with a note or without: the loaded waypoint is found by its tag.
#[test]
fn load_0x007c4520_the_waypoint_is_found_by_its_tag() {
    for map_note in [None, Some(note(true))] {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: Some(300),
            tag: Some("wp_dest".into()),
            map_note,
            ..Default::default()
        });
        assert_eq!(world.by_tag("wp_dest", 0), Some(id));
    }
}
