use super::*;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::plots::plot::PlotData;
use crate::world::state::object::ObjectType;

/// Fixture: the controlled creature's area id.
const AREA: u32 = 77;

/// `Journal::RebuildPlotDestinations` (0x006F20E0) and `RebuildPlotGivers` (0x006F2038) compare areas with the
/// controlled creature's (`GetControlledCreatureAreaId` 0x0069D320): the player's creature is the one a new world
/// controls.
#[test]
fn plot_pin_area_is_the_controlled_creatures() {
    let mut world = World::default();
    let hero = world.hero();
    world.put_in_area(hero, AREA);
    assert_eq!(plot_pin_area(&world), Some(AREA));
    assert_ne!(plot_pin_area(&world), Some(OBJECT_INVALID));
}

fn plot(resref: &str, name: u32, entry_type: i32, parent: &str) -> PlotData {
    PlotData {
        guid: resref.to_owned(),
        resref: resref.to_owned(),
        name,
        entry_type,
        parent: parent.to_owned(),
        ..PlotData::default()
    }
}

/// A heading "group", the quest "quest" under it, the board quest "sub" under the quest, and the quest "other".
fn map_plots() -> [PlotData; 4] {
    [
        plot("group", 1, 14, ""),
        plot("quest", 2, 1, "group"),
        plot("sub", 3, 12, "quest"),
        plot("other", 4, 1, ""),
    ]
}

fn root(guid: &str) -> (u32, String) {
    let mut w = World::default();
    crate::test_support::enter_plots(&mut w, map_plots());
    w.plots().manager.root_plot(guid)
}

fn text(n: u32) -> String {
    format!("t{n}")
}

fn guids(g: &[&str]) -> Vec<String> {
    g.iter().map(|s| (*s).to_owned()).collect()
}

/// 0x006F22A7: a sub-plot's pins are active by, and named for, its topmost non-group ancestor.
#[test]
fn rebuild_plot_destinations_uses_the_root_plot() {
    assert_eq!(
        destination_tip(&guids(&["sub"]), "quest", &root, &text),
        ("t2".into(), true)
    );
    assert_eq!(
        destination_tip(&guids(&["sub"]), "sub", &root, &text),
        ("t2".into(), false)
    );
}

/// 0x006F22B6: the first GUID sets the tooltip even where it has no plot.
#[test]
fn rebuild_plot_destinations_names_the_first_guid_even_unfound() {
    assert_eq!(
        destination_tip(&guids(&["none"]), "quest", &root, &text),
        (text(u32::MAX), false)
    );
}

/// 0x006F2339: the walk stops at the first match.
#[test]
fn rebuild_plot_destinations_stops_at_the_first_match() {
    assert_eq!(
        destination_tip(&guids(&["quest", "sub"]), "quest", &root, &text),
        ("t2".into(), true)
    );
    assert_eq!(
        destination_tip(&guids(&["other", "quest", "sub"]), "quest", &root, &text),
        ("t2".into(), true)
    );
}

/// 0x006F2332: the compare is exact, and an empty active name matches a GUID with no root (0x006F2339).
#[test]
fn rebuild_plot_destinations_compares_exactly_and_empty_matches_empty() {
    assert!(!destination_tip(&guids(&["quest"]), "QUEST", &root, &text).1);
    assert_eq!(
        destination_tip(&guids(&["none"]), "", &root, &text),
        (text(u32::MAX), true)
    );
    assert!(!destination_tip(&guids(&["quest"]), "", &root, &text).1);
}

/// A world whose hero (the controlled creature) stands in an area, and the journal's active plot "quest".
fn plot_world() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.plots_mut().journal.active_quest = "quest".to_owned();
    crate::test_support::enter_plots(&mut w, map_plots());
    (w, area)
}

/// A waypoint in an area with its HasMapNote (+0x440) and MapNoteEnabled (+0x444) flags.
fn waypoint(w: &mut World, area: u32, has: i32, enabled: i32) -> u32 {
    let id = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
    w.waypoint_mut(id).unwrap().map_note.has = has != 0;
    w.waypoint_mut(id).unwrap().map_note.enabled = enabled != 0;
    id
}

/// 0x007C4374-0x007C439F, then the push at 0x007C43CB: a noted, enabled waypoint in the controlled creature's area
/// is listed; no map note (JZ at 0x007C437C) is no listing, whatever the enabled flag says, and a disabled note (JZ
/// at 0x007C4385) is not listed.
#[test]
fn update_map_note_list_lists_an_enabled_note_in_the_controlled_area() {
    let (mut w, area) = plot_world();
    for (case, has, enabled, listed) in [
        ("noted, enabled", 1, 1, true),
        ("no note", 0, 1, false),
        ("disabled", 1, 0, false),
    ] {
        let wp = waypoint(&mut w, area, has, enabled);
        assert_eq!(update_map_note_list(&w, wp), listed, "{case}");
    }
}
/// JNZ at 0x007C439F: a note in another area than the controlled creature's is not listed.
#[test]
fn update_map_note_list_drops_a_note_in_another_area() {
    let (mut w, _) = plot_world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let wp = waypoint(&mut w, elsewhere, 1, 1);
    assert!(!update_map_note_list(&w, wp));
}

/// 0x007C438D-0x007C4390: a waypoint whose area is -1 is not listed, even with nothing controlled (the controlled
/// area -1 too, `GetControlledCreatureAreaId` 0x005D5CD0).
#[test]
fn update_map_note_list_drops_a_note_in_area_minus_one_with_none_controlled() {
    let (mut w, _) = plot_world();
    w.party_state_mut().selection.put(&[]);
    assert_eq!(crate::game::party::player::controlled_area(&w), OBJECT_INVALID);
    let wp = waypoint(&mut w, OBJECT_INVALID, 1, 1);
    assert!(!update_map_note_list(&w, wp));
}

/// 0x005D5CD0: the area compared is the controlled creature's, not the hero's: with a companion in another area
/// selected, the notes of that area are listed and the hero's are not.
#[test]
fn update_map_note_list_follows_the_controlled_creature_not_the_hero() {
    let (mut w, area) = plot_world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let companion = w.add(ObjectType::Creature, "c", "c", elsewhere, Vec3::ZERO);
    w.party_state_mut().selection.put(&[companion]);
    assert_eq!(crate::game::party::player::controlled_area(&w), elsewhere);
    let there = waypoint(&mut w, elsewhere, 1, 1);
    let here = waypoint(&mut w, area, 1, 1);
    assert!(update_map_note_list(&w, there));
    assert!(!update_map_note_list(&w, here));
}

/// The list holds CCWayPoints alone: a placeable carrying the same flags in the controlled area is not a map note.
#[test]
fn update_map_note_list_holds_waypoints_alone() {
    let (mut w, area) = plot_world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert!(w.waypoint(p).is_none(), "a placeable has no map note");
    assert!(!update_map_note_list(&w, p));
}

/// 0x007C43BF-0x007C43C2: pushed only where VectorIndexOf gives -1, so the list read over the world holds each
/// waypoint once, however often it was updated.
#[test]
fn update_map_note_list_lists_a_waypoint_once() {
    let (mut w, area) = plot_world();
    let wp = waypoint(&mut w, area, 1, 1);
    assert!(update_map_note_list(&w, wp) && update_map_note_list(&w, wp));
    let listed: Vec<u32> = w.ids().into_iter().filter(|&id| update_map_note_list(&w, id)).collect();
    assert_eq!(listed, [wp]);
}

/// The pins (`RebuildPlotGivers` 0x006F1FE0, `UpdateMapNoteList` 0x007C4370): a flagged, active plot giver in the
/// controlled creature's area is pinned with the PlotAssist option on and not with it off; an enabled map note is
/// pinned with its text and its type's icon; with no show each pin's `MapNoteVisible` is the object's flag as kept;
/// with no area nothing is pinned.
#[test]
fn pins_list_the_plot_givers_and_the_map_notes_with_their_kept_flags() {
    use super::{MapObject, pins};
    let (mut w, area) = plot_world();
    let giver = w.add(ObjectType::Creature, "giver", "giver", area, Vec3::new(1.0, 2.0, 0.0));
    w.standing_mut(giver).unwrap().map_marker.plot_giver = true;
    w.standing_mut(giver).unwrap().map_marker.map_note_visible = true;
    let note = waypoint(&mut w, area, 1, 1);
    let map_note = &mut w.waypoint_mut(note).unwrap().map_note;
    (map_note.kind, map_note.text) = (3, Some(7));
    let mut name = |o: &crate::world::state::object::Object| o.tag.clone();
    let icon = |kind: i32| format!("icon{kind}");
    let text = |id: u32| format!("text{id}");
    let ((givers, _, notes), fresh) = pins(&w, Some(area), (true, 1), None, &mut name, &icon, &text);
    assert_eq!(fresh, None, "no show, no flags worked out");
    let at = |name: &str, visible| MapObject {
        name: name.into(),
        x: 1.0,
        y: 2.0,
        visible,
    };
    assert_eq!(givers, [at("giver", true)]);
    let [n] = notes.as_slice() else {
        panic!("one note: {notes:?}")
    };
    assert_eq!((n.text.as_str(), n.icon.as_str()), ("text7", "icon3"));
    assert_eq!((n.at.name.as_str(), n.at.visible), ("text7|icon3", false));
    let ((givers, ..), _) = pins(&w, Some(area), (false, 1), None, &mut name, &icon, &text);
    assert!(givers.is_empty(), "PlotAssist off");
    let ((givers, destinations, notes), _) = pins(&w, None, (true, 1), None, &mut name, &icon, &text);
    assert!(
        givers.is_empty() && destinations.is_empty() && notes.is_empty(),
        "no area"
    );
}

fn rebuild(w: &World, plot_assist: bool) -> Vec<(u32, String, bool)> {
    rebuild_plot_destinations(w, plot_assist, &text)
}

/// 0x006F2153: with the PlotAssist option off there are no destination pins.
#[test]
fn rebuild_plot_destinations_is_empty_with_plot_assist_off() {
    let (mut w, area) = plot_world();
    let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
    assert_eq!(rebuild(&w, true), [(door, "t2".to_owned(), true)]);
    assert!(rebuild(&w, false).is_empty());
}

/// 0x006F219E: without a player there are no destination pins.
#[test]
fn rebuild_plot_destinations_is_empty_without_a_player() {
    let (mut w, area) = plot_world();
    w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
    let hero = w.hero();
    w.get_mut(hero).unwrap().kind = ObjectType::Placeable;
    w.remove_part::<crate::game::combat::CreatureData>(hero);
    assert!(rebuild(&w, true).is_empty());
}

/// 0x006F2453: an object is pinned only in the controlled creature's area; one with the tag elsewhere is not.
#[test]
fn rebuild_plot_destinations_pins_only_the_controlled_area() {
    let (mut w, area) = plot_world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let here = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.add(ObjectType::Placeable, "door", "door", elsewhere, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
    assert_eq!(rebuild(&w, true), [(here, "t2".to_owned(), true)]);
}

/// 0x006F2449: an inactive object with the tag gets no pin.
#[test]
fn rebuild_plot_destinations_skips_an_inactive_object() {
    let (mut w, area) = plot_world();
    let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
    w.activity_mut(door).unwrap().active = false;
    assert!(rebuild(&w, true).is_empty());
}

/// 0x006F2482: every pinned object of a tag carries that tag's tooltip and mark; a tag no GUID of which is the
/// active plot's root keeps the first GUID's name, unmarked.
#[test]
fn rebuild_plot_destinations_gives_each_pin_its_tags_tooltip_and_mark() {
    let (mut w, area) = plot_world();
    let a = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "door", "door", area, Vec3::ZERO);
    let c = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![
        ("chest".into(), guids(&["other"])),
        ("door".into(), guids(&["other", "sub"])),
    ];
    assert_eq!(
        rebuild(&w, true),
        [
            (c, "t4".to_owned(), false),
            // The tag index's order (`World::tagged`): the last registered first.
            (b, "t2".to_owned(), true),
            (a, "t2".to_owned(), true),
        ]
    );
}

/// 0x006F24E1: the tags are walked in the map's order, each tag's objects in the tag index's order, and an object
/// of any kind with the tag is pinned (a waypoint as well as a placeable).
#[test]
fn rebuild_plot_destinations_walks_the_map_then_each_tags_objects() {
    let (mut w, area) = plot_world();
    let way = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
    let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"])), ("wp".into(), guids(&["other"]))];
    assert_eq!(
        rebuild(&w, true),
        [(door, "t2".to_owned(), true), (way, "t4".to_owned(), false)]
    );
}

/// 0x006F23F5 to 0x006F24CC: every object with the tag is pinned, whatever its kind, in the tag index's order (the
/// newest registration of a tag first), one that fails a test skipped without ending the walk.
#[test]
fn rebuild_plot_destinations_pins_every_object_of_a_tag_in_the_index_order() {
    let (mut w, area) = plot_world();
    let first = w.add(ObjectType::Placeable, "mark", "mark", area, Vec3::ZERO);
    let off = w.add(ObjectType::Creature, "mark", "mark", area, Vec3::ZERO);
    let last = w.add(ObjectType::Waypoint, "mark", "mark", area, Vec3::ZERO);
    w.activity_mut(off).unwrap().active = false;
    w.plots_mut().journal.destinations = vec![("mark".into(), guids(&["quest"]))];
    assert_eq!(
        rebuild(&w, true),
        [(last, "t2".to_owned(), true), (first, "t2".to_owned(), true)]
    );
}

/// 0x006F213B: the list is emptied and built anew at each call, so a pin whose object went inactive or whose tag
/// left the map is gone at the next, and the active mark follows the journal's active plot.
#[test]
fn rebuild_plot_destinations_builds_the_list_anew_each_call() {
    let (mut w, area) = plot_world();
    let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    w.plots_mut().journal.destinations = vec![("chest".into(), guids(&["quest"])), ("door".into(), guids(&["quest"]))];
    assert_eq!(
        rebuild(&w, true),
        [(chest, "t2".to_owned(), true), (door, "t2".to_owned(), true)]
    );
    w.activity_mut(chest).unwrap().active = false;
    w.plots_mut().journal.active_quest = "other".to_owned();
    assert_eq!(rebuild(&w, true), [(door, "t2".to_owned(), false)]);
    w.plots_mut().journal.destinations.clear();
    assert!(rebuild(&w, true).is_empty());
}
