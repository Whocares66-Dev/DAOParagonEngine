//! The area list in memory (`CSAreaList`): its file read into entries, its areas built under their ids, one of them
//! stepped a frame, and the list let go at a swap.

use super::*;

/// When the module steps its area list, the area list shall immediately step the next entry's area in read order, a
/// missing area counting, and none past the last, then start again. [`CCModule::UpdateAreaList` 0x005FE200, CALL at
/// 0x005FE20D; `CSAreaList::UpdateStep` 0x006FA700: 0x006FA746, 0x006FA766; `CCArea::UpdateTimerAndEffects` 0x0067A050]
#[test]
fn the_area_list_steps_one_area_a_frame_in_read_order_then_starts_again() {
    let mut w = bare_world();
    let arrived = area(&mut w, "a");
    let first = area(&mut w, "b");
    lists(&mut w, &[("b", "l", None), ("gone", "l", None), ("a", "l", None)]);
    entered(&mut w, arrived);
    due_effect(&mut w, arrived);
    due_effect(&mut w, first);
    let mut stepped = Vec::new();
    for _ in 0..4 {
        stepped.push((
            list_step(&mut w),
            list_cursor(&w),
            holds_effect(&w, first),
            holds_effect(&w, arrived),
        ));
    }
    let want = [
        (true, 1, false, true),
        (true, 2, false, true),
        (true, 3, false, false),
        (false, 0, false, false),
    ];
    assert_eq!(
        stepped, want,
        "b read first, then the missing entry, then a; the call past the last steps none"
    );
    due_effect(&mut w, first);
    due_effect(&mut w, arrived);
    assert!(list_step(&mut w));
    assert_eq!(
        (holds_effect(&w, first), holds_effect(&w, arrived)),
        (false, true),
        "the first entry again"
    );
}

/// If the module has no current list, or a current list of no entries, then the area list shall never step an area and
/// keep its cursor at the first entry. [`CCModule::UpdateAreaList` 0x005FE200: `JZ` at 0x005FE20B; `CSAreaList::
/// UpdateStep` 0x006FA700: 0x006FA71E..0x006FA726, 0x006FA746]
#[test]
fn with_no_list_or_an_empty_one_no_area_is_ever_stepped() {
    let mut w = bare_world();
    let a = area(&mut w, "a");
    let b = area(&mut w, "b");
    lists(&mut w, &[("a", "l", None), ("b", "l", None)]);
    due_effect(&mut w, a);
    due_effect(&mut w, b);
    for frame in 0..3 {
        assert!(!list_step(&mut w), "no current list, frame {frame}");
        assert_eq!(list_cursor(&w), 0);
    }
    assert!(holds_effect(&w, a) && holds_effect(&w, b));
    w.module_lists_mut().current_list = Some("empty".into());
    for frame in 0..2 {
        assert!(!list_step(&mut w), "an empty list, frame {frame}");
        assert_eq!(list_cursor(&w), 0);
    }
}

/// When the party enters an area of another list, the area list shall immediately start its step at that list's first
/// entry, and an area of the same list shall leave the step where it was. [`CSAreaList::CSAreaList` 0x006FBE50 zeroes
/// +0xC4 at 0x006FBEA7; `ReadAreas` 0x006FBFF0 zeroes +0xC4 and +0xC8 at 0x006FC361]
#[test]
fn a_new_list_starts_its_step_at_its_first_entry_and_a_door_within_the_list_keeps_it() {
    let mut w = bare_world();
    lists(
        &mut w,
        &[("a", "l", None), ("b", "l", None), ("c", "m", None), ("d", "m", None)],
    );
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|t| area(&mut w, t));
    for id in [a, b, c, d] {
        due_effect(&mut w, id);
    }
    entered(&mut w, a);
    assert!(list_step(&mut w));
    entered(&mut w, b);
    assert_eq!(list_cursor(&w), 1, "a door within the list");
    assert!(list_step(&mut w));
    assert!(!holds_effect(&w, b));
    entered(&mut w, d);
    assert_eq!(list_cursor(&w), 0, "the new list's cursor");
    assert!(list_step(&mut w));
    assert_eq!(
        (holds_effect(&w, c), holds_effect(&w, d)),
        (false, true),
        "the new list's first entry first"
    );
}

/// When a list is read from its file, the area list shall immediately hold an entry for each element with an Area_Name,
/// in the file's order: its name lowered or the save tree's tag, and its Area_ID. [`CSAreaList:: ReadAreas` 0x006FBFF0:
/// the loop 0x006FC0D0..0x006FC165, the found flag 0x006FC14A, the default 0x006FC0E5, `CResRef::CopyLowered`
/// 0x00A2A090 at 0x006FC145, 0x006FC0AB, 0x006FC0C8]
#[test]
fn a_lists_file_reads_into_entries_in_its_order() {
    let no_id = crate::world::transition::NO_AREA_ID;
    let named = |n: &str| (n == "lot100ar").then(|| "lot100ar_lothering".to_owned());
    let read = read_areas(
        &[
            element(Some("c"), Some(7)),
            element(None, Some(2)),
            element(Some("Den100AR"), None),
            element(Some("LOT100AR"), Some(no_id)),
        ],
        named,
    );
    let want = [("c", Some(7)), ("den100ar", None), ("lot100ar_lothering", None)];
    let got: Vec<(&str, Option<u32>)> = read.iter().map(|(a, id, _)| (a.as_str(), *id)).collect();
    assert_eq!(got, want);
    assert!(read.iter().all(|(_, _, list)| list == "l"));
    assert!(read_areas(&[], |_| Some("a".to_owned())).is_empty(), "no Area_List");
}

/// When an area list is read again, the area list shall immediately hold only that read's entries, in their order, which
/// its step walks. [`CSAreaList::ReadAreas` 0x006FBFF0: the resize to 0 at 0x006FC076]
#[test]
fn a_list_read_again_holds_only_its_new_entries() {
    let mut w = bare_world();
    list_read(&mut w, &[element(Some("old"), None)]);
    list_read(&mut w, &[element(Some("b"), None), element(Some("a"), None)]);
    area_lists(&mut w, &["a", "b"], "l");
    let a = area(&mut w, "a");
    entered(&mut w, a);
    assert_eq!(list_entries(&w), ["b", "a"]);
    let mut w = bare_world();
    list_read(&mut w, &[]);
    area_lists(&mut w, &["a"], "l");
    let a = area(&mut w, "a");
    entered(&mut w, a);
    assert!(list_entries(&w).is_empty(), "an empty Area_List");
}

/// When an area list is loaded, the area list shall build in this order its entries' unbuilt areas, the arrival in its
/// entry's turn, none of another list and none built in any case. [`CSAreaList::LoadAreas` 0x006FABB0: 0x006FAC12,
/// 0x006FAC14, 0x006FADB6]
#[test]
fn a_lists_load_builds_its_unbuilt_areas_in_read_order() {
    let mut w = bare_world();
    lists(&mut w, &[("b", "l", None), ("a", "l", None), ("c", "l", None)]);
    let a = area(&mut w, "a");
    crate::world::area::enter_area(&mut w, a);
    assert_eq!(
        areas_to_build(&w, "a"),
        ["b", "a", "c"],
        "the arrival in its entry's turn"
    );
    let (mut w, _) = campaign();
    assert_eq!(areas_to_build(&w, "a"), ["a", "b", "c"], "d is another list's");
    area(&mut w, "B");
    assert_eq!(areas_to_build(&w, "a"), ["a", "c"], "b found as B");
    area(&mut w, "c");
    assert_eq!(areas_to_build(&w, "a"), ["a"]);
    let mut alone = bare_world();
    let level = area(&mut alone, "level");
    crate::world::area::enter_area(&mut alone, level);
    assert_eq!(
        areas_to_build(&alone, "level"),
        ["level"],
        "an area of no list is loaded alone"
    );
}

/// A row of an area's build: the entry's Area_ID, the save tree's id, whether the entry's id is already taken, and the id
/// the area is made under.
struct Built {
    name: &'static str,
    entry: Option<u32>,
    saved: Option<u32>,
    asked: Option<u32>,
}

/// When an area list builds an area, the area list shall immediately make it under the save tree's id, else its
/// entry's, else the next free id, and the next free id where that id is taken. [`CSAreaList::LoadAreas` 0x006FABB0:
/// 0x006FAC4F, 0x006FACC4, 0x006FACD1, 0x006FAD52, 0x006FAD72; `WorldDatabase::AddObjectWithId` 0x004D6610]
#[test]
fn a_lists_area_is_made_under_the_saved_id_its_entrys_or_the_next_free() {
    let no_id = crate::world::transition::NO_AREA_ID;
    let rows = [
        Built {
            name: "the entry's id",
            entry: Some(700),
            saved: None,
            asked: Some(700),
        },
        Built {
            name: "the save's id over the entry's",
            entry: Some(700),
            saved: Some(900),
            asked: Some(900),
        },
        Built {
            name: "an entry of id 0xFFFFFFFF",
            entry: Some(no_id),
            saved: None,
            asked: None,
        },
        Built {
            name: "an entry of no id",
            entry: None,
            saved: None,
            asked: None,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        lists(&mut w, &[("a", "l", row.entry)]);
        assert_eq!(
            area_id_asked(&w, "A", row.saved),
            row.asked,
            "{}: found without case",
            row.name
        );
        let next = waypoint(&mut w, None) + 1;
        assert_eq!(
            list_area_made(&mut w, "a", row.saved),
            row.asked.unwrap_or(next),
            "{}",
            row.name
        );
    }
    let mut w = bare_world();
    let taken = waypoint(&mut w, None);
    lists(&mut w, &[("a", "l", None), ("b", "l", Some(taken))]);
    let a = list_area_made(&mut w, "a", None);
    crate::world::area::enter_area(&mut w, a);
    let b = list_area_made(&mut w, "b", None);
    assert_eq!(b, a + 1, "an id already taken gives the next free one");
    assert_eq!(
        game_object(&w, taken).map(|(_, kind)| kind),
        Some(ObjectType::Waypoint),
        "the object there untouched"
    );
    assert_eq!(area_named(&w, "b"), Some(b), "the entry names the area made");
    assert_eq!(list_entries(&w), ["a", "b"]);
    assert_eq!(areas_to_build(&w, "a"), ["a"], "not built again");
}

/// A row of a transition's letting go: the areas built, the list's order, the target, and the areas let go.
struct LetGo {
    name: &'static str,
    order: &'static [(&'static str, &'static str)],
    built: &'static [&'static str],
    target: &'static str,
    let_go: &'static [&'static str],
}

/// When a transition goes to another list, the area list shall let go each built area of the list in memory once, in
/// the list's order, passing over those never built; within the list, none. [`CSAreaList::~CSAreaList` 0x006FBEE0:
/// `GetAreaById` 0x005D5960, `JZ` 0x006FBF8E; `CSAreaList::WriteNextAreaToSave` 0x006FA5C0: 0x006FA5C3.. 0x006FA621,
/// 0x006FA5EF, 0x006FA639; `GameModeLoading::ReadArrivalPoint` 0x006C7080]
#[test]
fn a_swap_lets_go_each_built_area_of_the_list_in_its_order() {
    let campaign_order: &[(&str, &str)] = &[("a", "l"), ("b", "l"), ("c", "l"), ("d", "m")];
    #[rustfmt::skip]
    let rows = [
        LetGo { name: "within the list", order: campaign_order, built: &["b"], target: "b", let_go: &[] },
        LetGo { name: "a swap", order: campaign_order, built: &["b"], target: "d", let_go: &["a", "b"] },
        LetGo { name: "every area built", order: campaign_order, built: &["b", "c"], target: "d", let_go: &["a", "b", "c"] },
        LetGo { name: "another list's area built", order: campaign_order, built: &["d"], target: "d", let_go: &["a"] },
        LetGo { name: "b listed before a", order: &[("b", "l"), ("c", "l"), ("a", "l"), ("d", "m")], built: &["b"], target: "d", let_go: &["b", "a"] },
    ];
    for row in rows {
        let (mut w, _) = campaign();
        for tag in row.built {
            area(&mut w, tag);
        }
        let order: Vec<(&str, &str, Option<u32>)> = row.order.iter().map(|&(a, l)| (a, l, None)).collect();
        lists(&mut w, &order);
        let want: Vec<u32> = row.let_go.iter().map(|t| area_named(&w, t).expect("built")).collect();
        assert_eq!(areas_to_let_go(&w, row.target), want, "{}", row.name);
    }
    assert!(areas_to_let_go(&bare_world(), "d").is_empty(), "no list: none written");
    let (mut w, _) = campaign();
    let d = area(&mut w, "d");
    assert_eq!(w.get(d).expect("the area").list, "m");
}

/// When a swap lets its list's areas go, the area list shall immediately destroy each with its objects, so none of them
/// is found by tag or built any more, and the other list's areas and the module stay. [`CSAreaList::~CSAreaList`
/// 0x006FBEE0: `CCArea::DestroyContents` 0x00684760 at 0x006FBF92, the delete at 0x006FBF9F, resize(0) at 0x006FBFB1]
#[test]
fn the_areas_let_go_are_destroyed_with_their_objects_and_no_other() {
    let (mut w, a) = campaign();
    let b = area(&mut w, "b");
    let d = area(&mut w, "d");
    let in_a = object(&mut w, a, ObjectType::Placeable, "chest", Vec3::ZERO);
    let in_b = object(&mut w, b, ObjectType::Creature, "keeper", Vec3::ZERO);
    assert_eq!(
        by_tag(&mut w, "keeper", 0),
        in_b,
        "an area of the list not entered is in the tag index"
    );
    let areas = areas_to_let_go(&w, "d");
    let_go(&mut w, &areas);
    for id in [a, b, in_a, in_b] {
        assert!(!exists(&w, id), "{id} is let go");
    }
    assert_eq!(by_tag(&mut w, "keeper", 0), crate::scripting::value::OBJECT_INVALID);
    for tag in ["a", "b", "c"] {
        assert_eq!(area_named(&w, tag), None, "{tag} is not built");
    }
    let module = w.module();
    assert!(
        exists(&w, d) && exists(&w, module),
        "the other list's area and the module stay"
    );
}
