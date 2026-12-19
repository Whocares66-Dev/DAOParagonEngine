use super::*;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::plots::plot::PlotData;
use crate::world::state::object::ObjectType;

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

fn text(n: u32) -> String {
    format!("t{n}")
}

fn guids(g: &[&str]) -> Vec<String> {
    g.iter().map(|s| (*s).to_owned()).collect()
}

/// Journal::RebuildPlotDestinations (0x006F20E0, 0x006F22A7..0x006F2339) names the
/// first GUID's root until the first exact match with the active plot. Even the empty
/// resref of a missing root can match.
#[test]
fn destination_tooltips_follow_the_first_matching_root() {
    let (w, _) = plot_world();
    for (names, active, tip, marked) in [
        (&["sub"][..], "quest", "t2", true),
        (&["sub"], "sub", "t2", false),
        (&["none"], "quest", "t4294967295", false),
        (&["quest", "sub"], "quest", "t2", true),
        (&["other", "quest", "sub"], "quest", "t2", true),
        (&["quest"], "QUEST", "t2", false),
        (&["none"], "", "t4294967295", true),
        (&["quest"], "", "t2", false),
    ] {
        let root = |guid: &str| {
            assert!(guid != "sub" || names.len() == 1, "lookup continued after a match");
            w.plots().manager.root_plot(guid)
        };
        assert_eq!(
            destination_tip(&guids(names), active, &root, &text),
            (tip.to_owned(), marked),
            "{names:?} {active}"
        );
    }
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

/// CCWayPoint::UpdateMapNoteList (0x007C4370) includes each enabled, noted waypoint
/// in the controlled creature's area once. The map reads this list through pins.
#[test]
fn the_map_lists_only_enabled_notes_in_the_controlled_area() {
    let (mut w, area) = plot_world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let companion = w.add(ObjectType::Creature, "c", "c", elsewhere, Vec3::ZERO);
    w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let here = waypoint(&mut w, area, 1, 1);
    w.waypoint_mut(here).unwrap().map_note.text = Some(1);
    let there = waypoint(&mut w, elsewhere, 1, 1);
    w.waypoint_mut(there).unwrap().map_note.text = Some(2);
    waypoint(&mut w, area, 0, 1);
    waypoint(&mut w, area, 1, 0);
    waypoint(&mut w, OBJECT_INVALID, 1, 1);

    // 0x005D5CD0 returns -1 with nothing controlled. A waypoint in area -1 still cannot appear.
    let hero = w.hero();
    for (controlled, expected) in [
        (&[hero][..], vec!["t1"]),
        (&[hero], vec!["t1"]),
        (&[companion], vec!["t2"]),
        (&[], vec![]),
    ] {
        w.party_state_mut().selection.put(controlled);
        let ((_, _, notes), _) = pins(
            &w,
            Some(area),
            (true, 1),
            None,
            &mut |o| o.tag.clone(),
            &|_| String::new(),
            &text,
        );
        assert_eq!(
            notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(),
            expected,
            "{controlled:?}"
        );
    }
}

/// The pins (`RebuildPlotGivers` 0x006F1FE0, `UpdateMapNoteList` 0x007C4370): a flagged, active plot giver in the
/// controlled creature's area is pinned with the PlotAssist option on and not with it off; an enabled map note is
/// pinned with its text and its type's icon; with no show each pin's `MapNoteVisible` is the object's flag as kept;
/// with no area nothing is pinned.
#[test]
fn pins_list_the_plot_givers_and_the_map_notes_with_their_kept_flags() {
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

/// While a map note holds a text of its own, its pin shall show that text and not the talk table's text of its strref;
/// a note with no text of its own shall show its strref's text, and a note with neither shall show the empty text.
/// [`TlkString::ReadFromStruct` 0x0062ED60 sets a save's own text through `LocString::SetText` 0x004D1BB0, which marks
/// it resolved; `LocString::GetText` 0x004D1EB0 resolves only an unresolved string; `CCWayPoint::Load` 0x007C4520
/// gives a save without the field 16714 its plain text through `SetMapNoteText` 0x007C3950, its strref none]
#[test]
fn a_map_note_with_its_own_text_shows_it_whatever_its_strref() {
    let cases: [(&str, Option<i32>, &str, &str); 5] = [
        ("an own text over a strref", Some(7), "Old Camp", "Old Camp"),
        ("an own text with no strref", None, "Old Camp", "Old Camp"),
        ("an own text with the strref of none", Some(-1), "Old Camp", "Old Camp"),
        ("a strref alone", Some(7), "", "t7"),
        ("neither", None, "", ""),
    ];
    for (rule, strref, own, shown) in cases {
        let (mut w, area) = plot_world();
        let note = waypoint(&mut w, area, 1, 1);
        let map_note = &mut w.waypoint_mut(note).unwrap().map_note;
        (map_note.kind, map_note.text, map_note.text_string) = (3, strref, own.to_owned());
        let icon = |kind: i32| format!("icon{kind}");
        let ((_, _, notes), _) = pins(&w, Some(area), (true, 1), None, &mut |o| o.tag.clone(), &icon, &text);
        let [n] = notes.as_slice() else {
            panic!("one note: {notes:?}")
        };
        assert_eq!(n.text, shown, "{rule}");
        assert_eq!(n.at.name, format!("{shown}|icon3"), "{rule}");
    }
}

/// A note whose strref is the id of none (-1, `LocString::Reset` 0x004D1B80) and that has no text of its own shall
/// show the empty text: the talk table has no such string (`LocString::Resolve` 0x004D1D50 leaves the text empty).
#[test]
fn a_map_note_with_the_strref_of_none_shows_nothing() {
    let (mut w, area) = plot_world();
    let note = waypoint(&mut w, area, 1, 1);
    w.waypoint_mut(note).unwrap().map_note.text = Some(-1);
    let ((_, _, notes), _) = pins(
        &w,
        Some(area),
        (true, 1),
        None,
        &mut |o| o.tag.clone(),
        &|_| String::new(),
        &text,
    );
    assert_eq!(notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), [""]);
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
