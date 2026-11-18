//! The areas' contract (the module, the area list, the area and its lists, rooms, the creature tree, teams): what a script,
//! a player or a save can observe of where objects are, asked at core's boundary, each property with the exe's addresses.
//! The last part asks the objects placed in an area (part B of the areas sheets): the triggers and the first SPAWN.

use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, SET_LOCATION_MODE_READD, set_location};
use crate::math::Vec3;
use crate::scripting::commands::names::{DO_AREA_TRANSITION, GET_OBJECT_BY_TAG, GET_TEAM, SET_TAG, SET_TEAM_ID};
use crate::scripting::events::EventData;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::call;
use crate::world::World;
use crate::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, AREALOAD_SPECIAL, area_load_steps, arrive};
use crate::world::area_objects::{ENTER, EXIT};
use crate::world::rooms::{
    DARK_HIDDEN, DARK_SEEN_BEFORE, RoomSeen::InView, RoomSeen::NeverSeen, RoomSeen::SeenBefore, RoomVisibility,
};
use crate::world::state::object::ObjectType;
use std::collections::HashMap;
use std::sync::Arc;

fn text(t: &str) -> Value {
    Value::String(Arc::from(t))
}

/// A module with two areas, "a" and "b", and the hero, alive and controlled, standing in "a".
fn two_areas() -> (World, u32, u32, u32) {
    let (mut w, a) = crate::test_support::world();
    let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.set_dead_for_test(hero, false);
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
    w.take_due_for_test();
    (w, hero, a, b)
}

/// The script's SetLocation of `object` into `area` (`ScriptCommand::SETLOCATION` 0x0065B3B0 through the class's
/// SetLocation, mode 0).
fn script_moves(w: &mut World, object: u32, area: u32) {
    crate::scripting::delivery::functions(w).set_location(object, area, Vec3::ZERO, None);
}

/// The area events due now, as (area, kind, creator), in the queue's order: queued with no delay, and none run yet.
fn area_events(w: &mut World) -> Vec<(u32, i32, u32)> {
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| matches!(q.event.kind, ENTER | EXIT))
        .map(|(to, q)| (to, q.event.kind, q.event.creator))
        .collect()
}

/// Property 1 (`CCObject::SetLocation` 0x00696F90, `CCArea::RemoveObject` 0x0068B050, `CCArea::AddObject` 0x0068BF90): the
/// controlled creature put into another area makes the area it left hear EXIT and the one it entered ENTER, each from the
/// creature, queued, so neither script runs inside the call. Exact.
#[test]
fn the_controlled_creature_moving_between_areas_makes_them_hear_exit_then_enter() {
    let (mut w, hero, a, b) = two_areas();
    script_moves(&mut w, hero, b);
    assert_eq!(w.get(hero).unwrap().area, b);
    assert_eq!(area_events(&mut w), [(a, EXIT, hero), (b, ENTER, hero)]);
}

/// Property 1's gates (0x0068B0DC, 0x0068C061, 0x006800F0 at 0x0068B11B and 0x0068C067): a dead creature sends no EXIT, a
/// forced re-add no ENTER, an area with the event switched off neither, and any other object tells the area nothing.
/// Exact.
#[test]
fn exit_and_enter_are_withheld_for_the_dead_the_readded_the_switched_off_and_any_other_object() {
    struct Case {
        name: &'static str,
        set_up: fn(&mut World, u32, u32, u32) -> u32,
        mode: i32,
        heard: fn(u32, u32, u32) -> Vec<(u32, i32, u32)>,
    }
    let cases = [
        Case {
            name: "a dead controlled creature sends no EXIT, still ENTER",
            set_up: |w, hero, _, _| {
                w.set_dead_for_test(hero, true);
                hero
            },
            mode: SET_LOCATION_MODE_MOVE,
            heard: |hero, _, b| vec![(b, ENTER, hero)],
        },
        Case {
            name: "a re-add into its own area sends EXIT and no ENTER",
            set_up: |_, hero, _, _| hero,
            mode: SET_LOCATION_MODE_READD,
            heard: |hero, a, _| vec![(a, EXIT, hero)],
        },
        Case {
            name: "areas with both events off hear neither",
            set_up: |w, hero, a, b| {
                w.set_event_enabled(a, EXIT, false);
                w.set_event_enabled(b, ENTER, false);
                hero
            },
            mode: SET_LOCATION_MODE_MOVE,
            heard: |_, _, _| vec![],
        },
        Case {
            name: "another creature tells the areas nothing",
            set_up: |w, _, a, _| w.add(ObjectType::Creature, "c", "c", a, Vec3::ZERO),
            mode: SET_LOCATION_MODE_MOVE,
            heard: |_, _, _| vec![],
        },
    ];
    for case in cases {
        let (mut w, hero, a, b) = two_areas();
        let mover = (case.set_up)(&mut w, hero, a, b);
        let to = if case.mode == SET_LOCATION_MODE_READD { a } else { b };
        set_location(
            &mut crate::scripting::delivery::functions(&mut w),
            mover,
            to,
            Vec3::ZERO,
            case.mode,
        );
        assert_eq!(area_events(&mut w), (case.heard)(hero, a, b), "{}", case.name);
    }
}

/// Property 2 (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, `CCArea::RaiseAreaLoadSpecialEvent` 0x0067F1C0, the light
/// loading's placement 0x006C8420): an area's script hears AREALOAD_SPECIAL at once, then, from one drain, the arrival's
/// ENTER and PRELOADEXIT, then POSTLOADEXIT; the creator of each the controlled creature, on every load of the area.
/// Exact.
#[test]
fn an_areas_load_runs_its_special_at_once_then_enter_and_its_load_events_from_the_drain() {
    for saved in [false, true] {
        for load in 0..2 {
            let (mut w, hero, a, _) = two_areas();
            let mut heard: Vec<(i32, u32)> = Vec::new();
            arrive(&mut w, a);
            area_load_steps(&mut w, a, saved, &mut |_, area, e: EventData| {
                assert_eq!(area, a);
                heard.push((e.kind, e.creator));
            });
            heard.extend(
                std::iter::from_fn(|| w.next_due_to())
                    .filter(|(to, _)| *to == a)
                    .map(|(_, q)| (q.event.kind, q.event.creator)),
            );
            let step = crate::world::area::SAVED_LOAD_STEP * i32::from(saved);
            assert_eq!(
                heard,
                [
                    (AREALOAD_SPECIAL + i32::from(saved), hero),
                    (ENTER, hero),
                    (AREALOAD_PRELOADEXIT + step, hero),
                    (AREALOAD_POSTLOADEXIT + step, hero)
                ],
                "saved {saved}, load {load}"
            );
        }
    }
}

/// GetObjectByTag (command 211) run by the hero.
fn by_tag(w: &mut World, tag: &str, nth: i32) -> Value {
    let hero = w.hero();
    call(w, hero, GET_OBJECT_BY_TAG, &[text(tag), Value::Int(nth)])[0].clone()
}

/// Property 3 (`CCModule::ForScript_GetObjectByTag` 0x005FF450 over the tag index 0x00602650, 0x005FF370): the n-th of the
/// objects registered under exactly the tag, the latest registered first, whatever their type or area, none past the
/// last; the case counts. Exact.
#[test]
fn get_object_by_tag_answers_the_latest_registered_first_whatever_its_type_or_area() {
    let (mut w, _, a, b) = two_areas();
    let first = w.add(ObjectType::Placeable, "gate", "p", a, Vec3::ZERO);
    let second = w.add(ObjectType::Creature, "gate", "c", b, Vec3::ZERO);
    let third = w.add(ObjectType::Waypoint, "gate", "w", a, Vec3::ZERO);
    w.add(ObjectType::Waypoint, "Gate", "w", a, Vec3::ZERO);
    let found: Vec<Value> = (0..4).map(|n| by_tag(&mut w, "gate", n)).collect();
    assert_eq!(
        found,
        [
            Value::Object(third),
            Value::Object(second),
            Value::Object(first),
            Value::Object(OBJECT_INVALID)
        ]
    );
}

/// Property 3's SetTag (command 210, `CCObject::SetTag` registering again 0x00600270) and its cut (64 characters,
/// 0x005FF370): an object given a tag is registered under it then, so it is found ahead of those registered before it;
/// tags equal in their first 64 characters are one tag. Exact.
#[test]
fn an_object_given_a_tag_is_found_first_under_it_and_tags_are_cut_to_64_characters() {
    let (mut w, hero, a, _) = two_areas();
    let old = w.add(ObjectType::Placeable, "gate", "p", a, Vec3::ZERO);
    let renamed = w.add(ObjectType::Placeable, "door", "p", a, Vec3::ZERO);
    call(&mut w, hero, SET_TAG, &[Value::Object(renamed), text("gate")]);
    assert_eq!(by_tag(&mut w, "gate", 0), Value::Object(renamed));
    assert_eq!(by_tag(&mut w, "gate", 1), Value::Object(old));
    let long = "x".repeat(64);
    let tagged = w.add(ObjectType::Placeable, &format!("{long}a"), "p", a, Vec3::ZERO);
    assert_eq!(by_tag(&mut w, &format!("{long}b"), 0), Value::Object(tagged));
}

/// The objects of `area` nearest `at` that the outward sweep over the x list finds, `count` asked
/// (`CCArea::GetNearestObjectsToLocation` 0x00684DD0).
fn nearest(w: &World, area: u32, at: Vec3, count: usize) -> Vec<u32> {
    let sorted = w.objects_by_x(area);
    crate::world::area_index::nearest_objects(
        &sorted,
        at,
        u32::MAX,
        count,
        |id| {
            w.get(id).map(|o| crate::world::area_index::Spatial {
                kind: o.kind as u8,
                pos: o.position,
            })
        },
        |id| w.get(id).map(|o| o.position.x),
    )
}

/// Property 4 (`CCArea::GetNearestObjectsToLocation` 0x00684DD0, `FindObjectIndexByX` 0x0067CD00): candidates in ascending
/// squared distance in three axes, an equal distance after the one found before it; the candidate whose x distance alone
/// ends a side once the count is held is still put in (0x00684CAD); a position whose x is above every object's finds
/// nothing. Exact.
#[test]
fn the_nearest_objects_come_by_distance_in_three_axes_and_none_past_the_last_x() {
    let (mut w, _, a, _) = two_areas();
    let place = |w: &mut World, at: Vec3| w.add(ObjectType::Placeable, "p", "p", a, at);
    let anchor = place(&mut w, Vec3::new(10.0, 0.0, 0.0));
    let high = place(&mut w, Vec3::new(11.0, 0.0, 3.0));
    let near = place(&mut w, Vec3::new(12.0, 0.0, 0.0));
    let left = place(&mut w, Vec3::new(8.0, 0.0, 0.0));
    let found = nearest(&w, a, Vec3::new(10.0, 0.0, 0.0), 3);
    assert!(
        !found.contains(&anchor),
        "the first object at or past the x is never visited"
    );
    let hero = w.hero();
    assert_eq!(
        found,
        [left, near, high, hero],
        "2 m left, then 2 m right found after it, then 3.16 m; the hero at the origin ends the left side and is still put in"
    );
    assert!(nearest(&w, a, Vec3::new(50.0, 0.0, 0.0), 3).is_empty());
}

/// GetTeam (command 808) of creatures, run by the hero.
fn team(w: &mut World, team: i32) -> Vec<u32> {
    let hero = w.hero();
    match call(
        w,
        hero,
        GET_TEAM,
        &[Value::Int(team), Value::Int(ObjectType::Creature.bit())],
    )
    .as_slice()
    {
        [Value::Array(_, members)] => members
            .to_vec()
            .iter()
            .map(|v| match v {
                Value::Object(o) => *o,
                v => panic!("a member that is no object: {v:?}"),
            })
            .collect(),
        other => panic!("GetTeam answers one array, not {other:?}"),
    }
}

fn join_team(w: &mut World, o: u32, team: i32) {
    let hero = w.hero();
    call(w, hero, SET_TEAM_ID, &[Value::Object(o), Value::Int(team)]);
}

/// Property 5 (`CCArea::GetTeam` 0x0066E3D0, `CCArea::AddObjectToTeam` 0x00687980): the current area's members of the team
/// in the order they joined it; team -1 has none. Exact.
#[test]
fn get_team_lists_the_current_areas_members_in_join_order_and_team_minus_one_has_none() {
    let (mut w, _, a, b) = two_areas();
    let [x, y, z] = [0, 1, 2].map(|_| w.add(ObjectType::Creature, "c", "c", a, Vec3::ZERO));
    let away = w.add(ObjectType::Creature, "c", "c", b, Vec3::ZERO);
    for o in [z, away, x, y] {
        join_team(&mut w, o, 7);
    }
    join_team(&mut w, x, -1);
    assert_eq!(team(&mut w, 7), [z, y]);
    assert!(team(&mut w, -1).is_empty());
}

/// Property 5's second join (`CCObject::SetLocation` 0x00696F90 calling `AddObjectToTeam` at 0x0069703B whether or not the
/// object moved; 0x00687980 pushes with no test for the id already listed): an object placed again in the area it is in is
/// in its team's list twice. Exact.
#[test]
fn an_object_placed_again_in_its_own_area_is_listed_twice_in_its_team() {
    let (mut w, _, a, _) = two_areas();
    let [x, y] = [0, 1].map(|_| w.add(ObjectType::Creature, "c", "c", a, Vec3::ZERO));
    join_team(&mut w, x, 7);
    join_team(&mut w, y, 7);
    set_location(
        &mut crate::scripting::delivery::functions(&mut w),
        x,
        a,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(team(&mut w, 7), [x, y, x]);
}

/// The layout of rooms 1, 2 and 3, each seeing the others; 1 and 2 joined, 2 and 3 joined, and with `round`, 1 and 3
/// joined too.
fn three_rooms(round: bool) -> RoomVisibility {
    let sees = HashMap::from([(1, vec![2, 3]), (2, vec![1, 3]), (3, vec![1, 2])]);
    let connects = if round {
        HashMap::from([(1, vec![2, 3]), (2, vec![1, 3]), (3, vec![2, 1])])
    } else {
        HashMap::from([(1, vec![2]), (2, vec![1, 3]), (3, vec![2])])
    };
    RoomVisibility::for_level("level".into(), sees, connects)
}

/// A door's state table (`placeable_states`): state 0 open, state 1 shut, which blocks sight (BlockVis, the row's last cell).
struct Doors;
impl crate::world::game::Data for Doors {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
        match state {
            OPEN => Some([0; 7]),
            SHUT => Some([0, 0, 0, 0, 0, 0, 1]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(2)
    }
}

/// The door's open state and its shut one.
const OPEN: i32 = 0;
const SHUT: i32 = 1;

/// A door between rooms 2 and 3 of `area`, standing in `state`, made by the area's read and entered with its placeables.
fn door(w: &mut World, area: u32, state: i32) -> u32 {
    let id = w.add_waiting(None, ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let o = w.get_mut(id).unwrap();
    o.appearance = 1;
    o.state.insert(crate::world::rooms::ROOM_1, 2);
    o.state.insert(crate::world::rooms::ROOM_2, 3);
    o.placeable.as_mut().unwrap().load(state);
    w.enter_waiting_objects(&[area], Some(&Doors));
    id
}

/// One frame of the area's rooms (`CCArea::Update` 0x0068AF30): the seen states worked out where due, then each room's
/// fade stepped by `dt` (`CRoom::UpdateDarkness` 0x005D2DF0). Whether the states were worked out.
fn frame(w: &mut World, area: u32, rooms: &mut RoomVisibility, party: &[i32], dt: f32) -> bool {
    let worked = w.update_area_rooms(area, rooms, party, false, Some(&Doors)).is_some();
    rooms.advance_fades(dt);
    worked
}

/// Property 6 (`CCArea::RoomsSeen` 0x006886F0, the pair test 0x00686A70, `CRoom::SetSeen` 0x005D2210): a room the party
/// stands in or sees through rooms with no blocking door between is in view (no darkness, shown); one seen before is
/// shown at 0.7; one never seen is hidden. A closed door hides what is beyond it only where no other open way leads there.
/// Exact.
#[test]
fn rooms_are_in_view_seen_before_or_never_seen_and_a_closed_door_hides_only_what_has_no_other_way() {
    let (mut w, _, a, b) = two_areas();
    let shut = door(&mut w, a, SHUT);
    let mut rooms = three_rooms(false);
    frame(&mut w, a, &mut rooms, &[1], 0.0);
    let states = |r: &RoomVisibility| [1, 2, 3].map(|room| r.state_of(room));
    assert_eq!(states(&rooms), [Some(InView), Some(InView), Some(NeverSeen)]);
    w.get_mut(shut).unwrap().active = false;
    frame(&mut w, a, &mut rooms, &[3], 0.0);
    w.get_mut(shut).unwrap().active = true;
    frame(&mut w, a, &mut rooms, &[1], 0.0);
    assert_eq!(states(&rooms), [Some(InView), Some(InView), Some(SeenBefore)]);
    door(&mut w, b, SHUT);
    let mut round = three_rooms(true);
    frame(&mut w, b, &mut round, &[1], 0.0);
    assert_eq!(states(&round), [Some(InView), Some(InView), Some(InView)]);
    assert_eq!(
        [Some(InView), Some(SeenBefore), Some(NeverSeen)].map(crate::world::rooms::dark_target),
        [0.0, DARK_SEEN_BEFORE, DARK_HIDDEN]
    );
    assert!(!crate::world::rooms::room_shown(DARK_HIDDEN));
}

/// Property 6's timing (`CCArea::Update` 0x0068AF30, +0x608 set at 0x0068C190 and 0x0074FAF7): the states are worked out
/// again only when the party's rooms change, a door is registered or a placeable naming a room has its state set; a
/// door's state set by any other way changes nothing until one of them. Exact.
#[test]
fn rooms_change_only_when_the_partys_rooms_change_a_door_is_registered_or_its_state_set() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = three_rooms(false);
    assert!(frame(&mut w, a, &mut rooms, &[1], 0.0), "the area as made");
    assert!(!frame(&mut w, a, &mut rooms, &[1], 0.0), "the same rooms, no door");
    let shut = door(&mut w, a, SHUT);
    assert!(frame(&mut w, a, &mut rooms, &[1], 0.0), "a door registered");
    assert_eq!(
        rooms.state_of(3),
        Some(SeenBefore),
        "seen before the door was, behind it now"
    );
    // Opened behind the area's back (its active byte), the door changes nothing seen.
    w.get_mut(shut).unwrap().active = false;
    assert!(!frame(&mut w, a, &mut rooms, &[1], 0.0));
    assert_eq!(rooms.state_of(3), Some(SeenBefore));
    // Its state set by the script command: the rooms are worked out again, through the door as it stands.
    w.get_mut(shut).unwrap().active = true;
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Doors);
    f.for_script_set_placeable_state(shut, OPEN, false);
    assert!(frame(&mut w, a, &mut rooms, &[1], 0.0), "a state set on a door");
    assert_eq!(rooms.state_of(3), Some(InView));
}

/// Property 6's keeping (`CCArea` +0x460; written at 0x00683C80, field 0x3E92, read at 0x0068B1B0): the rooms ever seen
/// are the area's, kept while its layout is let go and another area is shown, and given back with an area read from a
/// save, so a room seen before is shown dimmed at once. Exact.
#[test]
fn the_rooms_ever_seen_are_the_areas_kept_while_another_is_shown_and_restored_with_a_saved_area() {
    let (mut w, _, a, b) = two_areas();
    let mut rooms = three_rooms(false);
    frame(&mut w, a, &mut rooms, &[3], 0.0);
    let mut other = three_rooms(false);
    door(&mut w, b, SHUT);
    frame(&mut w, b, &mut other, &[1], 0.0);
    assert_eq!(w.rooms_ever_seen(a), [3, 1, 2]);
    assert_eq!(w.rooms_ever_seen(b), [1, 2]);
    // Shown again with the door between 2 and 3 shut: room 3, out of view, was seen before.
    door(&mut w, a, SHUT);
    let mut again = three_rooms(false);
    frame(&mut w, a, &mut again, &[1], 0.0);
    assert_eq!(again.state_of(3), Some(SeenBefore));
    let read = w.add(ObjectType::Area, "c", "c", w.module(), Vec3::ZERO);
    w.restore_rooms_ever_seen(read, vec![3]);
    door(&mut w, read, SHUT);
    let mut restored = three_rooms(false);
    frame(&mut w, read, &mut restored, &[1], 0.0);
    assert_eq!(restored.state_of(3), Some(SeenBefore));
}

/// Property 7 (`CCArea::BuildCreatureTree` 0x00686C10, `KDCreatureTree` 0x00685B50, `RemoveCreature` 0x0067B4F0): a sphere
/// query answers from the tree built at the frame's start, but each creature is measured where it stands now, and one
/// that left the area since is not met. Exact.
#[test]
fn a_sphere_query_measures_each_creature_where_it_stands_now_and_never_meets_one_that_left() {
    let (mut w, hero, a, b) = two_areas();
    let walker = w.add(ObjectType::Creature, "c", "c", a, Vec3::ZERO);
    // Apart on both axes: `RemoveCreature` descends on the split, and a creature on a split's own coordinate goes left.
    let leaver = w.add(ObjectType::Creature, "c", "c", a, Vec3::new(1.0, 1.0, 0.0));
    w.get_mut(hero).unwrap().position = Vec3::new(100.0, 0.0, 0.0);
    crate::world::area::creature_tree::rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
    w.get_mut(walker).unwrap().position = Vec3::new(50.0, 0.0, 0.0);
    script_moves(&mut w, leaver, b);
    let met =
        crate::world::area::creature_tree::creatures_near(&w, a, crate::world::rooms::RoomMask::ALL, Vec3::ZERO, 5.0);
    assert!(met.is_empty(), "met {met:?}");
}

/// Property 9 (`CCModule::ForScript_DoAreaTransition` 0x00600A40, the loading mode's 0x006C7080): a tag no area has answers
/// 0 and asks nothing; the area the controlled creature is in answers 1 and the load drops it; another area answers 1
/// and is asked for. Exact.
#[test]
fn do_area_transition_answers_by_the_tag_and_drops_the_area_the_party_is_in() {
    let (mut w, hero, _, _) = two_areas();
    let go = |w: &mut World, tag: &str| call(w, hero, DO_AREA_TRANSITION, &[text(tag), text("wp")]);
    assert_eq!(go(&mut w, "nowhere"), [Value::Int(0)]);
    assert_eq!(w.transition_asked(), None);
    assert_eq!(go(&mut w, "a"), [Value::Int(1)]);
    assert!(
        crate::world::transition::is_current_area(Some("a"), "a"),
        "the load drops it"
    );
    assert_eq!(go(&mut w, "b"), [Value::Int(1)]);
    assert_eq!(w.transition_asked(), Some(("b".into(), "wp".into())));
}

// Part B, the objects placed in an area (areas-sheets.md, "Candidate contract properties (half B)"): the triggers' enter
// and exit, and the first entry's SPAWN.

/// The trigger events due now, as (trigger, kind, creator), in the queue's order.
fn trigger_events(w: &mut World) -> Vec<(u32, i32, u32)> {
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| matches!(q.event.kind, ENTER | EXIT))
        .map(|(to, q)| (to, q.event.kind, q.event.creator))
        .collect()
}

/// A square trigger of side 2 with its corner at (x, 0), in `area`'s list of script triggers.
fn square_trigger(w: &mut World, area: u32, x: f32) -> u32 {
    let id = w.add(ObjectType::Trigger, "t", "t", area, Vec3::new(x, 0.0, 0.0));
    let outline = vec![
        crate::math::Vec2::new(x, 0.0),
        crate::math::Vec2::new(x + 2.0, 0.0),
        crate::math::Vec2::new(x + 2.0, 2.0),
        crate::math::Vec2::new(x, 2.0),
    ];
    w.triggers.push((id, outline));
    id
}

/// Part B, property 7 (`CCCreature::RefreshTriggerMembership` 0x006B2F70, `UpdateTriggerSet` 0x006AE100,
/// `CCObject::QueueEvent` 0x00698850): a creature that leaves one trigger and enters another makes the one left hear EXIT
/// and then the one entered ENTER, each queued with the creature as creator; a dead creature is in no trigger, so the one
/// it died in hears EXIT. Exact.
#[test]
fn a_creature_crossing_triggers_makes_the_one_left_hear_exit_before_the_one_entered_hears_enter() {
    let (mut w, _, a, _) = two_areas();
    let first = square_trigger(&mut w, a, 0.0);
    let second = square_trigger(&mut w, a, 10.0);
    let c = w.add(ObjectType::Creature, "c", "c", a, Vec3::new(1.0, 1.0, 0.0));
    w.set_dead_for_test(c, false);
    w.take_due_for_test();
    crate::game::combat::aoe::refresh_trigger_membership(&mut w, c);
    assert_eq!(trigger_events(&mut w), [(first, ENTER, c)]);
    w.get_mut(c).unwrap().position = Vec3::new(11.0, 1.0, 0.0);
    crate::game::combat::aoe::refresh_trigger_membership(&mut w, c);
    assert_eq!(trigger_events(&mut w), [(first, EXIT, c), (second, ENTER, c)]);
    w.set_dead_for_test(c, true);
    crate::game::combat::aoe::refresh_trigger_membership(&mut w, c);
    assert_eq!(trigger_events(&mut w), [(second, EXIT, c)]);
}

/// Part B, property 8 (a placeable's add-to-area 0x00750B10, a trigger's 0x0079B6B0, the loads 0x0074FE30 and 0x0079A7E0):
/// a placeable or trigger placed in an area for the first time hears SPAWN once, queued, and not again when placed in
/// another; one a save restored hears none. Exact.
#[test]
fn a_placed_object_hears_spawn_at_its_first_entry_alone_and_never_when_restored() {
    let spawns = |w: &mut World, id: u32| {
        std::iter::from_fn(|| w.next_due_to())
            .filter(|(to, q)| *to == id && q.event.kind == crate::scripting::events::SPAWN)
            .count()
    };
    for kind in [ObjectType::Placeable, ObjectType::Trigger] {
        let (mut w, _, a, b) = two_areas();
        let fresh = w.add(kind, "p", "p", OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(fresh).unwrap().disabled_events.clear();
        script_moves(&mut w, fresh, a);
        assert_eq!(spawns(&mut w, fresh), 1, "{kind:?}: its first entry");
        script_moves(&mut w, fresh, b);
        assert_eq!(spawns(&mut w, fresh), 0, "{kind:?}: placed again");
        let restored = w.add(kind, "r", "r", OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(restored).unwrap().disabled_events.clear();
        w.mark_spawned(restored);
        script_moves(&mut w, restored, a);
        assert_eq!(spawns(&mut w, restored), 0, "{kind:?}: restored from a save");
    }
}

/// A module whose list "l" holds the areas "a" and "b", in that order, nothing of it built.
fn list_of_two() -> World {
    let mut w = World::default();
    let entries = [("a", "l"), ("b", "l")];
    w.list_order = crate::world::transition::ListOrder(
        entries
            .iter()
            .map(|(a, l)| crate::world::transition::ListEntry::read(a, l, None))
            .collect(),
    );
    w.set_area_lists(entries.iter().map(|(a, l)| (a.to_string(), l.to_string())));
    w.take_due_for_test();
    w
}

/// What one area's read makes, in `CCArea::ReadFromSave`'s order (0x006882C0): a waypoint and a trigger entering as
/// they are read (the trigger's SetLocation with its SPAWN), a placeable and a creature made to wait; the restored ones
/// marked spawned. Answers the area and its (waypoint, trigger, placeable, creature).
fn read_area(w: &mut World, tag: &str, restored: bool) -> (u32, [u32; 4]) {
    let area = crate::world::area::add_area_object(w, None, tag, "", Default::default(), None);
    let waypoint = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::new(4.0, 0.0, 0.0));
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::new(3.0, 0.0, 0.0));
    let placeable = w.add_waiting(None, ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
    let creature = w.add_waiting(None, ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
    for id in [trigger, placeable, creature] {
        w.get_mut(id).unwrap().disabled_events.clear();
        if restored {
            w.mark_spawned(id);
        }
    }
    w.add_to_area(trigger);
    (area, [waypoint, trigger, placeable, creature])
}

/// Property 10 (`CSAreaList::LoadAreas` 0x006FABB0, `CCArea::ReadFromSave` 0x006882C0, `CCArea::AddWaitingObjects`
/// 0x0067F420 from `GameModeLoading::IsAnyObjectLoading` 0x006C6EE0, the add-to-areas 0x006B6BC0, 0x00750B10, 0x0079B6B0):
/// a list's load builds every area of it in the list's order, the one arrived in in its turn; waypoints and triggers enter
/// as read, and only once every area is read do each area's placeables, then its creatures, enter, area after area; each
/// hears SPAWN at that first entry, and none when restored from a save. Exact.
#[test]
fn a_lists_load_builds_every_area_and_its_placeables_then_creatures_enter_after_the_whole_list_is_read() {
    let mut w = list_of_two();
    assert_eq!(
        crate::world::transition::areas_to_build(&w, "b"),
        ["a", "b"],
        "the arrival in its turn"
    );
    let (a, [wp_a, t_a, p_a, c_a]) = read_area(&mut w, "a", false);
    let (b, [_, t_b, p_b, c_b]) = read_area(&mut w, "b", false);
    assert!(
        !w.area_lists(a).unwrap().statics().contains(&p_a) && w.mobile_objects(a).is_empty(),
        "made, waiting"
    );
    w.enter_waiting_objects(&[a, b], None);
    assert_eq!(
        w.area_lists(a).unwrap().statics(),
        [wp_a, t_a, p_a],
        "read order, then the waiting"
    );
    assert_eq!(w.mobile_objects(b), [c_b]);
    let spawns: Vec<u32> = std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == crate::scripting::events::SPAWN)
        .map(|(to, _)| to)
        .collect();
    assert_eq!(spawns, [t_a, t_b, p_a, c_a, p_b, c_b]);

    let mut w = list_of_two();
    let (a, _) = read_area(&mut w, "a", true);
    w.enter_waiting_objects(&[a], None);
    let spawned = std::iter::from_fn(|| w.next_due_to()).any(|(_, q)| q.event.kind == crate::scripting::events::SPAWN);
    assert!(!spawned, "restored from a save: no SPAWN");
}

/// Property 8 (`CCModule::DropAreaList` 0x005FE140, `CSAreaList::~CSAreaList` 0x006FBEE0, `CCArea::DestroyContents`
/// 0x00684760, `CSAreaList::LoadAreas` 0x006FABB0 with the save tree's id 0x006FACD1): a list left is destroyed, every
/// object of its areas but the party's travelling members, with no event to any; an event still queued for one of their
/// ids stays queued, and the area built again under its saved id is found by it. Exact.
#[test]
fn a_list_left_is_destroyed_without_events_and_comes_back_under_its_ids() {
    let (mut w, hero, a, _) = two_areas();
    let other = w.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
    let mut held = EventData::new(1001);
    held.target = other;
    let at = w.now;
    w.queue_delayed(crate::scripting::events::Queued {
        at,
        event: held,
        script: None,
    });
    let before = w.queue_len();
    let gone = crate::world::transition::drop_area_list(&mut w, &[a]);
    assert!(gone.contains(&other) && !gone.contains(&hero), "the party travels on");
    assert!(w.get(other).is_none() && w.get(a).is_none());
    assert_eq!(w.queue_len(), before, "no event raised, the waiting one kept");
    let back = crate::world::area::add_area_object(&mut w, Some(a), "a", "", Default::default(), None);
    assert_eq!(back, a, "the area under the id the save tree kept");
    let again = w.add_waiting(Some(other), ObjectType::Creature, "o", "o", back, Vec3::ZERO);
    assert_eq!(again, other);
    w.enter_waiting_objects(&[back], None);
    assert!(
        w.pending_events()
            .iter()
            .any(|(to, q)| *to == other && q.event.kind == 1001),
        "the queued event reaches the object of that id"
    );
}
