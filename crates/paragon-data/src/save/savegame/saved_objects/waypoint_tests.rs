use super::*;

/// A saved waypoint made and loaded as the area's load does it: `add_waypoint`, then its record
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

/// CCWayPoint::Load (0x007C4520) restores the note only when HasMapNote is set, and registers the
/// tag in either case (0x007C4859). A disabled note still retains its type and text.
#[test]
fn loaded_waypoints_keep_their_tag_and_optional_note() {
    for (map_note, expected) in [
        (Some(note(true)), (true, true, 4, Some(1234))),
        (Some(note(false)), (true, false, 4, Some(1234))),
        (None, (false, false, 0, None)),
    ] {
        let (world, id) = waypoint_loaded(SavedWaypoint {
            id: Some(300),
            tag: Some("wp_dest".into()),
            active: Some(true),
            map_note: map_note.clone(),
            ..Default::default()
        });
        assert_eq!(world.by_tag("wp_dest", 0), Some(id));
        let n = &world.waypoint(id).unwrap().map_note;
        assert_eq!((n.has, n.enabled, n.kind, n.text), expected);
        assert_eq!(crate::save::map_notes::saved_map_note_of(world.waypoint(id)), map_note);
    }
}

/// CCWayPoint::Load (0x007C4520) sets the note's string whole and SaveToStruct (0x007C3C30) writes it whole: a text of
/// the note's own is kept beside its string reference, and alone where the note has none, through a load and a save.
/// An area's note after it, a talk-table string, replaces the string whole.
#[test]
fn load_0x007c4520_a_notes_own_text_is_kept_with_its_string_reference() {
    let unset = paragon_formats::save::NO_STRREF;
    for (text, kept_text) in [(Some(1234), Some(1234)), (None, None), (Some(unset), None)] {
        let map_note = paragon_formats::save::SavedMapNote {
            text,
            text_string: "Old Camp".into(),
            ..note(true)
        };
        let (mut world, id) = waypoint_loaded(SavedWaypoint {
            id: Some(300),
            tag: Some("wp".into()),
            map_note: Some(map_note.clone()),
            ..Default::default()
        });
        let n = &world.waypoint(id).unwrap().map_note;
        assert_eq!(
            (n.text, n.text_string.as_str()),
            (kept_text.map(|t: u32| t as i32), "Old Camp")
        );
        assert_eq!(
            crate::save::map_notes::saved_map_note_of(world.waypoint(id)),
            Some(paragon_formats::save::SavedMapNote {
                text: kept_text,
                ..map_note
            })
        );
        let of_the_area = paragon_assets::MapNote {
            enabled: true,
            kind: 4,
            text: 77,
        };
        crate::save::map_notes::set_map_note(world.waypoint_mut(id), Some(of_the_area));
        let n = &world.waypoint(id).unwrap().map_note;
        assert_eq!((n.text, n.text_string.as_str()), (Some(77), ""));
    }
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
