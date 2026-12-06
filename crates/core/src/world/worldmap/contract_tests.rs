//! The world map's contract (the area's page, part 5): what a script, the player or a save observes, each property asked
//! at the world map's boundary (the script commands, the movie's messages, the area load, the save) and named for what
//! it holds. Every property's results are exact: indexes, ids, statuses, events, and points read from the files' integers.
//!
//! Properties 9 to 11 are the explored map's, whose record is the app's map screen's today: the cell rules are core's
//! (`gui::panels::fog::Grid`) and asked here; what needs the record on the area is marked ignored with what must change.

use crate::gui::panels::fog::{Grid, SEEN};
use crate::scripting::commands::names::{
    OPEN_FADE_MAP, SET_WORLD_MAP_LOCATION_STATUS, SET_WORLD_MAP_PLAYER_LOCATION, SET_WORLD_MAP_PRIMARY,
    SET_WORLD_MAP_SECONDARY, WORLD_MAP_START_TRAVELLING,
};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::worldmap::PinStatus;
use crate::world::worldmap::journey::TravelState;
use crate::world::worldmap::test_support::{
    CAMP, CAMP_TO_REDCLIFFE, LOTHERING, REDCLIFFE, add_area, campaign, campaign_map, command, map,
    module_records_events, module_starts_travelling, party_in, pin, trail,
};

/// script.ldf's event types the world map raises.
const WORLD_MAP_CLOSED: i32 = 75;
const BEGIN_TRAVEL: i32 = 91;
const PRE_TRANSITION: i32 = 92;
const POST_TRANSITION: i32 = 103;

/// The kind of load an area transition is (`SetLoadKind` 7), which asks for the world map as its screen.
const AREA_TRANSITION_LOAD: i32 = 7;

/// The route of the primary map, before the encounter and after it.
fn route(w: &World) -> (Vec<(f32, f32)>, Vec<(f32, f32)>) {
    let (_, map) = w.world_map().primary().expect("a primary map");
    (
        map.route_before_encounter().to_vec(),
        map.route_after_encounter().to_vec(),
    )
}

/// The player pin of a map.
fn player(w: &World, map: u32) -> Option<u32> {
    w.world_map().map(map).and_then(|m| m.player())
}

/// Property 1: given the module is loaded, every `.map` resource is a map object a script finds by its tag, and each of
/// its pins a pin object found by its tag (0x00701990, 0x007C63C0, 0x007F6A80).
#[test]
fn every_map_and_pin_is_an_object_found_by_its_tag() {
    let (w, c) = campaign();
    assert_eq!(w.by_tag("wm_wow", 0), Some(c.map));
    assert_eq!(w.get(c.map).map(|o| o.kind), Some(ObjectType::Map));
    for (tag, id) in ["wml_wow_camp", "wml_wow_lothering", "wml_wow_redcliffe"]
        .into_iter()
        .zip(c.pins)
    {
        assert_eq!(w.by_tag(tag, 0), Some(id), "{tag}");
        assert_eq!(w.get(id).map(|o| o.kind), Some(ObjectType::MapPatch), "{tag}");
    }
}

/// Property 1: given a map whose parent is a loaded map with no parent of its own, that map is no object and its pins
/// and trails are the parent's, after the parent's own (0x00701550, 0x007C9440); the parent is found without case.
#[test]
fn an_add_ins_map_puts_its_pins_after_its_parents_and_is_no_map() {
    let child = crate::world::worldmap::maps::MapDef {
        parent: "Wide_Open_World".into(),
        trails: vec![trail("wml_wow_base", "wml_wow_camp", &[(5, 5)])],
        ..map("gwb_wide_open_world", vec![pin("wml_wow_base", "gwb100ar_base")])
    };
    let mut w = World::default();
    w.add_world_maps(vec![child, campaign_map()]);
    assert!(w.by_tag("gwb_wide_open_world", 0).is_none(), "the child is no map");
    let parent = w.by_tag("wm_wow", 0).expect("the parent");
    let tags: Vec<_> = w.world_map().pins_of(parent).map(|(_, p)| p.tag().to_owned()).collect();
    assert_eq!(
        tags,
        ["wml_wow_camp", "wml_wow_lothering", "wml_wow_redcliffe", "wml_wow_base"]
    );
    let base = w.by_tag("wml_wow_base", 0).expect("the child's pin is an object");
    assert_eq!(w.world_map().pin(base).map(|p| p.map()), Some(parent));
    // The child's trail is the parent's: a route from the base reaches the camp along it.
    w.set_world_map_primary(parent);
    w.world_map_mut().set_player_location(parent, base);
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Gui);
    assert!(w.world_map_travel("gwb100ar_base", CAMP));
    w.world_map_start_travelling("", "", None);
    assert_eq!(route(&w).1, [(5.0, 5.0)]);
}

/// Property 2: given `SetWorldMapPrimary` or `SetWorldMapSecondary`, each shown map's player pin is the first of its
/// pins whose area tag equals the current area's tag exactly, and is kept where none matches (0x00700A90, 0x007C5D60).
#[test]
fn setting_a_shown_map_puts_its_player_pin_at_the_current_area() {
    let cases: [(&str, &str, Option<usize>); 4] = [
        ("the party in Lothering", "lot100ar_lothering", Some(LOTHERING)),
        ("an area of no pin keeps the pin", "den100ar_interior", None),
        ("the tag compared with its case", "LOT100AR_LOTHERING", None),
        ("the party at the camp", "camp", Some(CAMP)),
    ];
    for (case, here, expected) in cases {
        for command_number in [SET_WORLD_MAP_PRIMARY, SET_WORLD_MAP_SECONDARY] {
            let (mut w, c) = campaign();
            let other = w.by_tag("wml_wow_redcliffe", 0).expect("pin");
            w.world_map_mut().set_player_location(c.map, other);
            party_in(&mut w, here);
            command(&mut w, command_number, &[Value::Object(c.map)], 1).expect("ran");
            let expected = expected.map_or(other, |i| c.pins[i]);
            assert_eq!(player(&w, c.map), Some(expected), "{case}, command {command_number}");
        }
    }
    // Of two pins of the area, the first.
    let mut w = World::default();
    w.add_world_maps(vec![map("wm_twins", vec![pin("first", "here"), pin("second", "here")])]);
    party_in(&mut w, "here");
    let twins = w.by_tag("wm_twins", 0).expect("map");
    w.set_world_map_primary(twins);
    assert_eq!(player(&w, twins), w.by_tag("first", 0));
}

/// Property 2: given an area load, each shown map's player pin is found again for the area entered (step 1 of the
/// area load, 0x006C8F74).
#[test]
fn an_area_load_puts_the_player_pin_at_the_area_entered() {
    let (mut w, c) = campaign();
    party_in(&mut w, "lot100ar_lothering");
    crate::world::area::area_load_steps(&mut w, false, &mut crate::world::area::queue_handed_on);
    assert_eq!(player(&w, c.map), Some(c.pins[LOTHERING]));
}

/// Property 2: given `SetWorldMapPlayerLocation(map, pin)`, the pin becomes the map's player pin only if it is one of
/// that map's own (0x007C68E0).
#[test]
fn a_scripts_player_pin_must_be_the_maps_own() {
    let (mut w, c) = campaign();
    w.add_world_maps(vec![map("wm_other", vec![pin("other_pin", "camp")])]);
    let foreign = w.by_tag("other_pin", 0).expect("pin");
    let set = |w: &mut World, pin: u32| {
        command(
            w,
            SET_WORLD_MAP_PLAYER_LOCATION,
            &[Value::Object(c.map), Value::Object(pin)],
            2,
        )
        .expect("ran");
    };
    set(&mut w, c.pins[REDCLIFFE]);
    assert_eq!(player(&w, c.map), Some(c.pins[REDCLIFFE]));
    set(&mut w, foreign);
    assert_eq!(
        player(&w, c.map),
        Some(c.pins[REDCLIFFE]),
        "another map's pin is refused"
    );
}

/// Property 2: given `GUIStatus` 0, `OpenPrimaryWorldMap` shows nothing (0x0060B260); `OpenFadeMap` is not so gated
/// (0x007000A0): its request is made whatever the status.
#[test]
fn a_gui_status_of_0_refuses_the_world_map_alone() {
    let refused = |name: &str, status| {
        let mut t = crate::gui::tree::Tree::default();
        t.handle_message_set_full_screen_gui_message(name, status, crate::gui::GameMode::Gui)
            .is_none()
    };
    assert!(refused("WorldMap", 0));
    assert!(!refused("WorldMap", 1));
    assert!(!refused("FadeMap", 0));
    let (mut w, _) = campaign();
    w.world_map_mut().set_gui_status(0);
    command(&mut w, OPEN_FADE_MAP, &[], 0).expect("ran");
    assert_eq!(
        w.interface().screen_asks,
        [crate::gui::panels::openers::ScreenAsk::FullScreen(
            crate::gui::full_screen::Screen::FadeMap
        )]
    );
}

/// Property 3: a pin's status (0x0066DA00). The first activation of a pin never active marks it and flashes it unless
/// suppressed, and no later activation flashes; any status other than the pin's moves the old one into `LastState`; the
/// same status changes nothing. Before any change `LastState` is the file's status (0x007F6D61).
#[test]
fn a_pins_status_flashes_on_its_first_activation_and_keeps_the_last() {
    struct Case {
        name: &'static str,
        /// The statuses set in turn, each with the suppress flag.
        sets: &'static [(i32, bool)],
        /// The pin's status, `LastState`, flash and active-once byte after them.
        after: (i32, i32, bool, bool),
    }
    // Lothering's file status is 1, not active.
    let cases = [
        Case {
            name: "untouched: the last state is the file's",
            sets: &[],
            after: (1, 1, false, false),
        },
        Case {
            name: "first activation flashes",
            sets: &[(2, false)],
            after: (2, 1, true, true),
        },
        Case {
            name: "a suppressed first activation marks and does not flash",
            sets: &[(2, true)],
            after: (2, 1, false, true),
        },
        Case {
            name: "a second activation does not flash",
            sets: &[(2, true), (3, false), (2, false)],
            after: (2, 3, false, true),
        },
        Case {
            name: "the same status changes nothing",
            sets: &[(5, false), (5, false)],
            after: (5, 1, false, false),
        },
        Case {
            name: "a status other than active never flashes",
            sets: &[(4, false)],
            after: (4, 1, false, false),
        },
    ];
    for case in cases {
        let (mut w, c) = campaign();
        let pin = c.pins[LOTHERING];
        for &(status, suppress) in case.sets {
            command(
                &mut w,
                SET_WORLD_MAP_LOCATION_STATUS,
                &[Value::Object(pin), Value::Int(status), Value::Int(i32::from(suppress))],
                3,
            )
            .expect("ran");
        }
        let p = w.world_map().pin(pin).expect("pin");
        let got = (
            p.status().0,
            p.last_state().0,
            p.recently_activated(),
            p.activated_once(),
        );
        assert_eq!(got, case.after, "{}", case.name);
    }
}

/// Property 4: given the movie's `AreaTransition(area, index)` with a primary map and a pin at the index, the module's
/// script has run BEGIN_TRAVEL before the handler returns (0x007006F0, `AIMaster::DeliverNow` at 0x00700812): the
/// travel it starts is under way when the message is handled.
#[test]
fn the_click_runs_the_modules_begin_travel_before_it_returns() {
    let (mut w, _) = campaign();
    module_starts_travelling(&mut w, "", "");
    assert!(w.world_map_travel("camp", REDCLIFFE));
    assert_eq!(w.world_map().travel_state(), TravelState::ToDestination);
    assert_eq!(route(&w).1, CAMP_TO_REDCLIFFE);
    assert_eq!(w.queue_len(), 0, "nothing left queued");
}

/// Property 4: BEGIN_TRAVEL's values: strings (the start pin's area, the destination's area, its waypoint), integers
/// (the start's terrain, the destination's, the destination map's type), object 0 the start pin, the module its target and
/// no creator; with no pin of the primary map of the area sent, the start's values are empty, 0 and the invalid object
/// (0x00700CA0, 0x007006F0).
#[test]
fn begin_travel_carries_the_start_and_the_destination() {
    for (from, start) in [("camp", true), ("den100ar_interior", false)] {
        let (mut w, c) = campaign();
        assert!(w.world_map_travel(from, REDCLIFFE));
        let raised = w.take_raised_now();
        assert_eq!(raised.len(), 1, "{from}");
        let (to, e) = &raised[0];
        assert_eq!(
            (*to, e.kind, e.target, e.creator),
            (w.module(), BEGIN_TRAVEL, w.module(), OBJECT_INVALID)
        );
        let (area, terrain, object) = if start {
            ("camp", 3, c.pins[CAMP])
        } else {
            ("", 0, OBJECT_INVALID)
        };
        assert_eq!(
            e.data.strings(),
            [area, "arl100ar_redcliffe_village", "wp_arrive"],
            "{from}"
        );
        assert_eq!(e.data.ints(), [terrain, 5, 7], "{from}");
        assert_eq!(e.data.objects(), [object], "{from}");
        assert_eq!(w.world_map().last_clicked_pin(), REDCLIFFE as u32);
    }
}

/// Property 4: a click on no pin, with no primary map, or in another mode than the GUI's raises nothing (0x00700CA0,
/// the handler registered for the GUI mode alone, 0x00718A60).
#[test]
fn a_click_on_nothing_raises_nothing() {
    let (mut w, _) = campaign();
    assert!(!w.world_map_travel("camp", 3), "past the pins");
    let (mut w2, _) = campaign();
    w2.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
    assert!(!w2.world_map_travel("camp", REDCLIFFE), "not the GUI mode");
    let mut w3 = World::default();
    w3.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Gui);
    assert!(!w3.world_map_travel("camp", 0), "no primary map");
    for w in [&mut w, &mut w2, &mut w3] {
        assert!(w.take_raised_now().is_empty());
    }
}

/// Property 5: given `WorldMapStartTravelling(area, waypoint[, pin])`, the route runs from the given pin, or the player
/// pin, to the primary map's pin at `LastClickedPinIndex` (0x007009DB); with both strings the state is ToEncounter and of
/// the route's n points the first k = rand() % (n - 2(n/3)) + n/3 + 1 come before the encounter (0x007C7AE3); with
/// either string empty the state is ToDestination and every point comes after.
#[test]
fn starting_a_journey_routes_to_the_last_clicked_pin_and_cuts_it_at_the_encounter() {
    let (mut w, _) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    let mut stream = *w.random();
    let n = CAMP_TO_REDCLIFFE.len();
    let k = (stream.crt_rand() as usize) % (n - 2 * (n / 3)) + n / 3 + 1;
    command(
        &mut w,
        WORLD_MAP_START_TRAVELLING,
        &[Value::String("ran270ar".into()), Value::String("start".into())],
        2,
    )
    .expect("ran");
    assert_eq!(w.world_map().travel_state(), TravelState::ToEncounter);
    assert_eq!(*w.random(), stream, "one draw of the C runtime's rand()");
    let (before, after) = route(&w);
    assert_eq!(before, CAMP_TO_REDCLIFFE[..k]);
    assert_eq!(after, CAMP_TO_REDCLIFFE[k..]);
    for (area, waypoint) in [("ran270ar", ""), ("", "start")] {
        let (mut w, _) = campaign();
        assert!(w.world_map_travel("camp", REDCLIFFE));
        w.world_map_start_travelling(area, waypoint, None);
        assert_eq!(
            w.world_map().travel_state(),
            TravelState::ToDestination,
            "{area:?} {waypoint:?}"
        );
        assert_eq!(
            route(&w),
            (Vec::new(), CAMP_TO_REDCLIFFE.to_vec()),
            "{area:?} {waypoint:?}"
        );
    }
}

/// Property 5: the route starts from the pin the script gives, else the player pin; with an encounter and no route,
/// one point halfway between the player pin and the destination comes before it, none after (0x007C7B91).
#[test]
fn a_journey_starts_from_the_scripts_pin_and_meets_an_encounter_of_no_route_halfway() {
    let (mut w, c) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", Some(c.pins[LOTHERING]));
    assert_eq!(route(&w).1, [(8.0, 8.0), (9.0, 9.0)], "from Lothering");
    // The camp is at (0, 0) and Redcliffe at (20, 20); a start of the destination itself has an empty route.
    w.world_map_start_travelling("ran270ar", "start", Some(c.pins[REDCLIFFE]));
    assert_eq!(route(&w), (vec![(10.0, 10.0)], Vec::new()));
}

/// Property 5: after a load, a journey a script starts before any click routes to the saved `LastClickedPinIndex`
/// (0x007009DB reads the attribute; the load sets it, 0x00701445).
#[test]
fn a_journey_started_after_a_load_routes_to_the_saved_destination() {
    let (mut w, _) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    let saved = w.world_map_for_save();
    let (mut loaded, _) = campaign();
    loaded.read_world_map_from_save(&saved);
    loaded.world_map_start_travelling("", "", None);
    assert_eq!(route(&loaded).1, CAMP_TO_REDCLIFFE);
}

/// Property 6: the route is the chain of trails of least total point count, found from the destination: of open pins
/// of equal cost the one of lowest index is taken first, and a pin reached again at an equal cost keeps its first route
/// (0x007C57E0, 0x007C6480). Two routes of equal length from `a` to `d`, by `b` or by `c`: the middle pin listed first
/// carries the route.
#[test]
fn the_route_is_the_least_and_of_equal_routes_the_first_pin_listed() {
    let trails = vec![
        trail("a", "b", &[(1, 0), (2, 0)]),
        trail("b", "d", &[(3, 0), (4, 0)]),
        trail("a", "c", &[(0, 1), (0, 2)]),
        trail("c", "d", &[(0, 3), (0, 4)]),
    ];
    let cases = [
        (
            "b listed before c",
            ["a", "b", "c", "d"],
            [(1.0, 0.0), (2.0, 0.0), (3.0, 0.0), (4.0, 0.0)],
        ),
        (
            "c listed before b",
            ["a", "c", "b", "d"],
            [(0.0, 1.0), (0.0, 2.0), (0.0, 3.0), (0.0, 4.0)],
        ),
    ];
    for (case, order, expected) in cases {
        let mut w = World::default();
        let pins = order.iter().map(|t| pin(t, t)).collect();
        w.add_world_maps(vec![crate::world::worldmap::maps::MapDef {
            trails: trails.clone(),
            ..map("wm_square", pins)
        }]);
        let m = w.by_tag("wm_square", 0).expect("map");
        w.set_world_map_primary(m);
        w.game_mode_controller_mut()
            .set_mode_for_test(crate::gui::GameMode::Gui);
        let a = w.by_tag("a", 0).expect("pin");
        w.world_map_mut().set_player_location(m, a);
        assert!(w.world_map_travel("a", 3));
        w.world_map_start_travelling("", "", None);
        assert_eq!(route(&w).1, expected, "{case}");
    }
}

/// Property 6: each trail is walked forward when the walk stands on its first tag, else backward (0x007C7720): the
/// campaign's second trail is written from Redcliffe's end and walked from Lothering's. Given no chain of trails, or a
/// start whose tag is not on the map, both lists are empty.
#[test]
fn a_trail_is_walked_from_the_end_reached_and_no_chain_is_no_route() {
    let (mut w, _) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", None);
    assert_eq!(route(&w).1[3..], [(8.0, 8.0), (9.0, 9.0)], "the second trail backward");
    w.add_world_maps(vec![map("wm_other", vec![pin("elsewhere", "camp")])]);
    let foreign = w.by_tag("elsewhere", 0).expect("pin");
    w.world_map_start_travelling("", "", Some(foreign));
    assert_eq!(route(&w), (Vec::new(), Vec::new()), "a start not on the map");
    let mut w = World::default();
    w.add_world_maps(vec![map("wm_islands", vec![pin("one", "one"), pin("two", "two")])]);
    let m = w.by_tag("wm_islands", 0).expect("map");
    w.set_world_map_primary(m);
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Gui);
    let pin = w.by_tag("one", 0).expect("pin");
    w.world_map_mut().set_player_location(m, pin);
    assert!(w.world_map_travel("one", 1));
    w.world_map_start_travelling("", "", None);
    assert_eq!(route(&w), (Vec::new(), Vec::new()), "no chain");
}

/// Property 7: given the pre-transition on the way to an encounter, the engine asks for the area transition to the
/// stored area and waypoint and raises no PRETRANSITION; on the way to the destination the module's script has run
/// PRETRANSITION (no parameters, the module its target) before the handler returns (0x00700B90, 0x00700830).
#[test]
fn the_pre_transition_goes_to_the_encounter_or_runs_the_modules_pretransition() {
    let (mut w, _) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("ran270ar", "start", None);
    w.take_raised_now();
    assert!(w.world_map_pre_transition());
    assert_eq!(w.transition_asked(), Some(("ran270ar".to_owned(), "start".to_owned())));
    assert!(w.take_raised_now().is_empty(), "no event on the way to an encounter");
    assert!(w.world_map().transition_begun());

    let (mut w, _) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", None);
    module_records_events(&mut w);
    w.take_raised_now();
    assert!(w.world_map_pre_transition());
    assert_eq!(
        w.world_map().gui_status(),
        PRE_TRANSITION,
        "the module's script ran in the call"
    );
    let raised = w.take_raised_now();
    assert_eq!(raised.len(), 1);
    let (to, e) = &raised[0];
    assert_eq!((*to, e.kind, e.target), (w.module(), PRE_TRANSITION, w.module()));
    assert!(e.data.ints().is_empty() && e.data.strings().is_empty() && e.data.objects().is_empty());
    assert_eq!(w.transition_asked(), None);
}

/// Property 7: an encounter's transition the module refuses (an area it has not) completes the encounter at once: the
/// journey goes on to the destination (0x00700C48).
#[test]
fn a_refused_encounter_goes_on_to_the_destination() {
    let (mut w, _) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("not_an_area", "start", None);
    assert!(w.world_map_pre_transition());
    assert_eq!(w.world_map().travel_state(), TravelState::ToDestination);
    assert_eq!(w.transition_asked(), None);
}

/// Property 7: given an area load whose screen is the world map, after a pre-transition and before the close, the
/// module's script runs POSTTRANSITION at the load's step 2, before the area's own load events, on every such load
/// (0x006C8FBA, 0x007008D0); with no begun transition, or another screen, none.
#[test]
fn each_load_under_a_begun_journey_runs_the_modules_posttransition_first() {
    for (case, begun, map_screen, raised) in [
        ("a journey's load", true, true, true),
        ("no transition begun", false, true, false),
        ("another load's screen", true, false, false),
    ] {
        let (mut w, _) = campaign();
        assert!(w.world_map_travel("camp", REDCLIFFE));
        w.world_map_start_travelling("", "", None);
        if begun {
            assert!(w.world_map_pre_transition());
        }
        w.set_load_kind(if map_screen { AREA_TRANSITION_LOAD } else { 2 });
        module_records_events(&mut w);
        w.take_due_for_test();
        add_area(&mut w, "arl100ar_redcliffe_village");
        for load in 0..2 {
            w.world_map_mut().set_gui_status(0);
            crate::world::area::area_load_steps(&mut w, false, &mut crate::world::area::queue_handed_on);
            let given: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
            assert_eq!(
                given.first() == Some(&POST_TRANSITION),
                raised,
                "{case}, load {load}: {given:?}"
            );
            assert_eq!(
                given.iter().filter(|&&k| k == POST_TRANSITION).count(),
                usize::from(raised),
                "{case}"
            );
            let ran = w.world_map().gui_status() == POST_TRANSITION;
            assert_eq!(ran, raised, "{case}, load {load}: the script ran in the step");
        }
    }
}

/// Property 7: given the movie's `WorldMapClosed(n)`, the journey has ended (state Idle, the transition no longer
/// begun) and the module's script has run WORLD_MAP_CLOSED with integer 0 the message's and the module its creator
/// (0x00700610).
#[test]
fn closing_the_map_ends_the_journey_and_runs_the_modules_closed_event() {
    for n in [0, 1] {
        let (mut w, _) = campaign();
        assert!(w.world_map_travel("camp", REDCLIFFE));
        w.world_map_start_travelling("", "", None);
        assert!(w.world_map_pre_transition());
        module_records_events(&mut w);
        w.take_raised_now();
        w.world_map_closed(n);
        assert_eq!(w.world_map().travel_state(), TravelState::Idle);
        assert!(!w.world_map().transition_begun());
        assert_eq!(w.world_map().gui_status(), WORLD_MAP_CLOSED, "ran in the call");
        let raised = w.take_raised_now();
        let (_, e) = &raised[0];
        assert_eq!(
            (e.kind, e.creator, e.data.ints()),
            (WORLD_MAP_CLOSED, w.module(), [n].as_slice())
        );
    }
}

/// Property 8: a save holds the shown maps' tags, the GUI status, the last pin clicked, and per map its tag, its player
/// pin's area, both route lists and its pins' tags, statuses, last statuses, flashes, once bytes and names; not the
/// journey (0x00700FE0, 0x007C61B0, 0x007F6B60). Its load gives the same record back.
#[test]
fn a_save_keeps_the_world_map_but_the_journey() {
    let (mut w, c) = campaign();
    w.add_world_maps(vec![map("wm_denerim", vec![pin("den_market", "den200ar_market")])]);
    let denerim = w.by_tag("wm_denerim", 0).expect("map");
    command(&mut w, SET_WORLD_MAP_SECONDARY, &[Value::Object(denerim)], 1).expect("ran");
    w.world_map_mut().set_gui_status(2);
    w.world_map_mut()
        .set_pin_status(c.pins[LOTHERING], PinStatus::ACTIVE, false);
    w.world_map_mut().set_pin_name(c.pins[REDCLIFFE], 4242);
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("ran270ar", "start", None);
    let saved = w.world_map_for_save();
    assert_eq!(
        (saved.primary.as_str(), saved.secondary.as_str()),
        ("wm_wow", "wm_denerim")
    );
    assert_eq!((saved.gui_status, saved.last_clicked_pin), (2, REDCLIFFE as u32));
    let wow = &saved.maps[0];
    assert_eq!((wow.tag.as_str(), wow.player_area.as_str()), ("wm_wow", "camp"));
    let lothering = &wow.pins[LOTHERING];
    assert_eq!(
        (
            lothering.status,
            lothering.last_state,
            lothering.recently_activated,
            lothering.activated_once
        ),
        (PinStatus::ACTIVE, PinStatus::NOT_ACTIVE, true, Some(true))
    );
    assert_eq!(wow.pins[REDCLIFFE].name, Some(4242));

    let (mut loaded, _) = campaign();
    loaded.add_world_maps(vec![map("wm_denerim", vec![pin("den_market", "den200ar_market")])]);
    loaded.read_world_map_from_save(&saved);
    assert_eq!(loaded.world_map_for_save(), saved);
    assert_eq!(
        loaded.world_map().travel_state(),
        TravelState::Idle,
        "the journey is not kept"
    );
    assert_eq!(loaded.world_map().encounter(), ("", ""));
}

/// Property 8: the load matches maps and pins by tag (one the save lacks keeps its file's values), replaces the routes
/// even by empty lists, and makes the player pin the first pin whose area is the saved one, kept where none is
/// (0x00701250, 0x007C7DD0, 0x007F7090).
#[test]
fn a_saves_load_matches_by_tag_and_replaces_the_routes() {
    let (mut w, c) = campaign();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", None);
    let mut save = w.world_map_for_save();
    let wow = &mut save.maps[0];
    wow.after.clear();
    wow.player_area = "lot100ar_lothering".into();
    wow.pins.retain(|p| p.tag != "wml_wow_lothering");
    wow.pins[0].status = PinStatus(5);
    save.maps.push(crate::world::worldmap::saved::SavedMap {
        tag: "wm_not_in_the_files".into(),
        ..Default::default()
    });
    let (mut loaded, _) = campaign();
    assert!(loaded.world_map_travel("camp", REDCLIFFE));
    loaded.world_map_start_travelling("", "", None);
    loaded.read_world_map_from_save(&save);
    assert_eq!(
        route(&loaded),
        (Vec::new(), Vec::new()),
        "the saved empty route replaces the map's"
    );
    let pin = |id| loaded.world_map().pin(id).expect("pin").status().0;
    assert_eq!(pin(c.pins[CAMP]), 5, "matched by tag");
    assert_eq!(pin(c.pins[LOTHERING]), 1, "not in the save: the file's");
    // The current area is the hero's (none of the pins'), so the setters' refresh keeps the saved area's pin.
    assert_eq!(player(&loaded, c.map), Some(c.pins[LOTHERING]));
    save.maps[0].player_area = "no_pin_of_this_area".into();
    loaded.read_world_map_from_save(&save);
    assert_eq!(
        player(&loaded, c.map),
        Some(c.pins[LOTHERING]),
        "no pin of the area: kept"
    );
}

/// A grid over a 60 m square from the origin: ten cells a side.
fn grid() -> Grid {
    Grid::new(0.0, 0.0, 60.0, 60.0)
}

/// Property 9: a position marks the cell of the nearest 6 m grid corner of the area's map rectangle (W = trunc(width /
/// 6), H = trunc(height / 6)); an index of W or H marks nothing; a cell once marked is cleared by nothing (0x007C9D20,
/// 0x007C9740, 0x007C9690).
#[test]
fn a_position_marks_the_cell_of_its_nearest_corner() {
    let cases = [
        ("just past a corner", (6.5, 6.5), Some((1, 1))),
        ("past half a cell rounds up", (9.5, 3.2), Some((2, 1))),
        ("the far edge is outside the grid", (59.0, 10.0), None),
        ("below the rectangle is the first cell", (-20.0, 0.0), Some((0, 0))),
    ];
    for (case, (x, y), cell) in cases {
        let mut g = grid();
        g.mark_position(x, y);
        assert_eq!(g.count(), u32::from(cell.is_some()), "{case}");
        if let Some(cell) = cell {
            assert!(g.is_set(cell), "{case}");
        }
    }
    let mut g = grid();
    g.mark_position(6.5, 6.5);
    g.mark_position(30.0, 30.0);
    g.mark_position(6.5, 6.5);
    assert!(g.is_set((1, 1)) && g.is_set((5, 5)), "nothing clears a marked cell");
}

/// Property 9: the controlled creature's position change marks its own area's record, at each change; another creature
/// marks nothing (0x006B5EF0).
#[test]
#[ignore = "the explored map moved onto the area in core, marked from the controlled creature's position change: today the app's map screen marks the hero's area by sampling"]
fn only_the_controlled_creatures_move_marks_its_areas_cells() {}

/// Property 10: an area's saved bits are taken, and a linked area's OR-ed in, only when their count is the grid's,
/// (W * H) / 8 + 1 bytes (0x007C9620, 0x007C9640).
#[test]
fn saved_cells_are_taken_only_at_the_grids_size() {
    let g = grid();
    let size = g.bytes().len();
    assert_eq!(size, 10 * 10 / 8 + 1);
    for (case, bytes, taken) in [
        ("the grid's size", vec![0b1; size], true),
        ("one byte short", vec![0b1; size - 1], false),
        ("one byte over", vec![0b1; size + 1], false),
    ] {
        let mut loaded = grid();
        assert_eq!(loaded.load(&bytes), taken, "{case}");
        let mut merged = grid();
        merged.mark_position(30.0, 30.0);
        assert_eq!(merged.merge(&bytes), taken, "{case}");
        assert_eq!(loaded.is_set((0, 0)), taken, "{case}");
        assert_eq!(merged.is_set((0, 0)), taken, "{case}");
        assert!(merged.is_set((5, 5)), "{case}: an OR keeps what was set");
    }
}

/// Property 10: the areas a script linked with `LinkAreaMiniMaps` share their saved cells at the area's load, and
/// `RevealCurrentMap` has every cell of the controlled creature's area explored when the command returns (0x0068B1B0,
/// 0x00665030, 0x007C9E00).
#[test]
#[ignore = "the explored map's load and RevealCurrentMap in core: today the app's map screen merges the linked areas and fills a revealed area's cells when it next draws"]
fn linked_areas_share_their_cells_and_a_reveal_is_whole_at_once() {}

/// Property 11: an object shows on the full map exactly when some explored cell's lower-left corner is at a planar
/// distance strictly below 34.2 m from it (0x007C9A50).
#[test]
fn a_map_note_shows_within_the_explored_reach() {
    assert_eq!(SEEN, 36.0 * 0.95);
    let mut g = grid();
    g.mark_position(0.0, 0.0);
    let cases = [
        ("at the corner", (0.0, 0.0), true),
        ("inside the reach on a diagonal", (24.0, 24.0), true),
        ("past the reach on a diagonal", (25.0, 25.0), false),
        ("just past the reach along x", (34.3, 0.0), false),
    ];
    for (case, (x, y), shown) in cases {
        assert_eq!(!g.no_explored_cell_near(x, y), shown, "{case}");
    }
    assert!(grid().no_explored_cell_near(0.0, 0.0), "nothing explored, nothing near");
}

/// Property 11: a plot destination shows regardless with the plot-assist option at 2 or more (0x007C9E30).
#[test]
fn plot_assist_shows_every_destination() {
    let mut w = World::default();
    let module = w.module();
    let far = w.add(
        ObjectType::Placeable,
        "far",
        "far",
        module,
        crate::math::Vec3::new(50.0, 50.0, 0.0),
    );
    let g = grid();
    for (assist, shown) in [(1, false), (2, true)] {
        let visible = g.update_map_note_visibility(&w, &[], &[], &[far], assist);
        assert_eq!(visible.get(&far), Some(&shown), "plot assist {assist}");
    }
}
