//! The world map's rules below its contract, each mechanism's cases in a table named for what the game does. The
//! contract (`contract_tests.rs`) asks what a script, the player and a save observe; these ask the rules it rests on
//! where a case of the contract does not reach them.

use crate::gui::GameMode;
use crate::gui::full_screen::Screen;
use crate::gui::panels::world_map::{Leg, TravelPoll, WorldMapView, message_with, travel};
use crate::gui::tree::Tree;
use crate::scripting::commands::names::{
    CLOSE_PRIMARY_WORLD_MAP, OPEN_PRIMARY_WORLD_MAP, SET_WORLD_MAP_GUI_STATUS, SET_WORLD_MAP_LOCATION_LOC_NAME,
    SET_WORLD_MAP_LOCATION_STATUS, SET_WORLD_MAP_PLAYER_LOCATION, SET_WORLD_MAP_PRIMARY, SET_WORLD_MAP_SECONDARY,
    WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER, WORLD_MAP_START_TRAVELLING,
};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::worldmap::journey::TravelState;
use crate::world::worldmap::maps::{MapDef, map_image_name, merge_loaded_maps};
use crate::world::worldmap::test_support::{
    CAMP, CAMP_TO_REDCLIFFE, LOTHERING, PinNames, REDCLIFFE, campaign, command, map, party_in, pin, trail, travel_on,
};
use crate::world::worldmap::{PinStatus, WorldMap};
use paragon_formats::save::SavedWorldMap;

/// The maps' tags after a merge.
fn tags(maps: &[MapDef]) -> Vec<&str> {
    maps.iter().map(|m| m.tag.as_str()).collect()
}

/// A map of `tag` whose parent is `parent`, with one pin of `tag`.
fn child(tag: &str, parent: &str) -> MapDef {
    MapDef {
        parent: parent.into(),
        ..map(tag, vec![pin(&format!("{tag}_pin"), tag)])
    }
}

/// The merge of the add-ins' maps into their parents: one pass over the maps in the order listed (0x00701550).
#[test]
fn an_add_ins_map_merges_into_its_parent_in_one_pass() {
    let cases: [(&str, Vec<MapDef>, &[&str], &[&str]); 6] = [
        (
            "a child after its parent",
            vec![map("p", vec![]), child("c", "p")],
            &["p"],
            &["c_pin"],
        ),
        (
            "a child before its parent",
            vec![child("c", "p"), map("p", vec![])],
            &["p"],
            &["c_pin"],
        ),
        (
            "a parent named with another case",
            vec![map("p", vec![]), child("c", "P")],
            &["p"],
            &["c_pin"],
        ),
        (
            "a parent not loaded keeps the child",
            vec![child("c", "absent"), map("p", vec![])],
            &["c", "p"],
            &[],
        ),
        (
            "a child of a child listed first is dropped with its pins",
            vec![child("g", "c"), child("c", "p"), map("p", vec![])],
            &["p"],
            &["c_pin"],
        ),
        (
            "a child of a child listed after its parent's merge stays a map",
            vec![child("c", "p"), child("g", "c"), map("p", vec![])],
            &["g", "p"],
            &["c_pin"],
        ),
    ];
    for (case, maps, left, expected) in cases {
        let merged = merge_loaded_maps(maps);
        assert_eq!(tags(&merged), left, "{case}");
        let p = merged.iter().find(|m| m.tag == "p").expect("the parent");
        let pins: Vec<_> = p.pins.iter().map(|p| p.tag.as_str()).collect();
        assert_eq!(pins, expected, "{case}");
    }
}

/// The lookups by name: a map by its tag, the first of two, exactly (`FindMapByName` 0x00700EB0); a pin by its tag on a
/// map, the last of two, exactly (`FindPinByTag` 0x007C6110); the Fade map by its resource, whatever its tag
/// (0x00701B5D).
#[test]
fn maps_and_pins_are_found_by_their_names() {
    let mut w = World::default();
    let fade = MapDef {
        name: "fade_map.map".into(),
        ..map("wm_fade", vec![])
    };
    w.add_world_maps(vec![
        map("twin", vec![pin("p", "a"), pin("p", "b")]),
        map("twin", vec![]),
        fade,
    ]);
    let wm = w.world_map();
    let first = wm.maps().next().map(|(id, _)| id);
    assert_eq!(wm.map_tagged("twin"), first, "the first of two maps");
    assert_eq!(wm.map_tagged("TWIN"), None, "exactly");
    let twin = first.expect("map");
    let last = wm.pin_tagged(twin, "p").expect("second pin on the first map");
    assert_eq!(wm.pin(last).unwrap().area(), "b", "the last of two pins");
    assert_eq!(wm.pin_tagged(twin, "P"), None, "exactly");
    assert_eq!(wm.fade_map().map(|(_, m)| m.tag()), Some("wm_fade"));
}

/// A map's picture: the client's language's, else English (`MapObject::LoadFromResource` 0x007C9019, 0x007C914F).
#[test]
fn a_maps_picture_falls_back_to_english() {
    let has = |name: &str| name == "wm_wow_fr-fr.dds";
    assert_eq!(map_image_name("wm_wow", "fr-fr", has), "wm_wow_fr-fr.dds");
    assert_eq!(map_image_name("wm_wow", "de-de", has), "wm_wow_en-us.dds");
}

/// The shown maps' setters and the refresh behind them (0x00700D80, 0x00700DB0, 0x00700E00, 0x00700A90).
#[test]
fn which_map_is_shown() {
    struct Case {
        name: &'static str,
        run: fn(&mut World, u32, u32),
        /// The primary and secondary after, by the map they are: the campaign's, Denerim's or none.
        shown: (Option<&'static str>, Option<&'static str>),
    }
    let cases = [
        Case {
            name: "an id that is no map clears the primary",
            run: |w, _, _| w.set_world_map_primary(OBJECT_INVALID),
            shown: (None, None),
        },
        Case {
            name: "the invalid object clears the secondary",
            run: |w, wow, _| {
                w.set_world_map_secondary(wow);
                w.set_world_map_secondary(OBJECT_INVALID);
            },
            shown: (Some("wm_wow"), None),
        },
        Case {
            name: "a swap with both set exchanges them",
            run: |w, _, den| {
                w.set_world_map_secondary(den);
                assert!(w.world_map_swap_maps());
            },
            shown: (Some("wm_denerim"), Some("wm_wow")),
        },
        Case {
            name: "two swaps give the maps back",
            run: |w, _, den| {
                w.set_world_map_secondary(den);
                assert!(w.world_map_swap_maps() && w.world_map_swap_maps());
            },
            shown: (Some("wm_wow"), Some("wm_denerim")),
        },
        Case {
            name: "a swap with one map unset does nothing",
            run: |w, _, _| assert!(!w.world_map_swap_maps()),
            shown: (Some("wm_wow"), None),
        },
    ];
    for case in cases {
        let (mut w, c) = campaign();
        w.add_world_maps(vec![map("wm_denerim", vec![pin("den_market", "den200ar_market")])]);
        let den = w.by_tag("wm_denerim", 0).expect("map");
        (case.run)(&mut w, c.map, den);
        let tag = |m: Option<(u32, &crate::world::worldmap::Map)>| m.map(|(_, m)| m.tag().to_owned());
        let shown = (tag(w.world_map().primary()), tag(w.world_map().secondary()));
        let expected = (case.shown.0.map(str::to_owned), case.shown.1.map(str::to_owned));
        assert_eq!(shown, expected, "{}", case.name);
    }
}

/// The refresh's own rules (0x00700A90): each shown map, the primary then the secondary, takes its pin of the current
/// area; with no current area nothing moves; the current area is the stage's while one is set
/// (`CCModule::CurrentArea`).
#[test]
fn the_player_pins_follow_the_current_area() {
    let (mut w, c) = campaign();
    w.add_world_maps(vec![map("wm_denerim", vec![pin("den_market", "lot100ar_lothering")])]);
    let den = w.by_tag("wm_denerim", 0).expect("map");
    w.set_world_map_secondary(den);
    party_in(&mut w, "lot100ar_lothering");
    w.refresh_player_pins();
    assert_eq!(
        w.world_map().map(c.map).unwrap().player(),
        Some(c.pins[LOTHERING]),
        "the primary"
    );
    assert_eq!(
        w.world_map().map(den).unwrap().player(),
        w.by_tag("den_market", 0),
        "the secondary"
    );
    // The stage's area, while one is set, is the current one.
    let stage = w.by_tag("arl100ar_redcliffe_village", 0).expect("area");
    w.module_lists_mut().stage_area = Some(stage);
    w.refresh_player_pins();
    assert_eq!(
        w.world_map().map(c.map).unwrap().player(),
        Some(c.pins[REDCLIFFE]),
        "the stage's area"
    );
    w.module_lists_mut().stage_area = None;
    let hero = w.hero();
    w.put_in_area(hero, OBJECT_INVALID);
    w.refresh_player_pins();
    assert_eq!(
        w.world_map().map(c.map).unwrap().player(),
        Some(c.pins[REDCLIFFE]),
        "no current area"
    );
}

/// The route's rules beyond the contract's: an encounter on a route of one or two points may be met at its end, every
/// point before it (k from n/3 + 1 to n - n/3, 0x007C7AEF); a destination past the map's pins has no route.
#[test]
fn an_encounter_on_a_short_route_may_take_every_point() {
    // BuildTravelPath (0x007C7720) with the first eight MSVC rand draws from seed 1.
    for (n, cuts) in [
        (1usize, [1; 8]),
        (2, [2, 2, 1, 1, 2, 1, 1, 1]),
        (3, [2; 8]),
        (4, [3, 3, 2, 2, 3, 2, 2, 2]),
    ] {
        let mut w = World::default();
        let points: Vec<(i32, i32)> = (0..n as i32).map(|i| (i, i)).collect();
        w.add_world_maps(vec![MapDef {
            trails: vec![trail("a", "b", &points)],
            ..map("m", vec![pin("a", "a"), pin("b", "b")])
        }]);
        travel_on(&mut w, "m", Some("a"));
        w.random_mut().crt_srand(1);
        for (draw, cut) in cuts.into_iter().enumerate() {
            assert!(w.world_map_travel("a", 1));
            w.world_map_start_travelling("x", "y", None);
            let (_, map) = w.world_map().primary().expect("map");
            let k = map.route_before_encounter().len();
            assert_eq!(k, cut, "{n} points, draw {draw}");
            assert_eq!(k + map.route_after_encounter().len(), n);
        }
    }
    let (mut w, _) = campaign();
    let saved = SavedWorldMap {
        primary: "wm_wow".into(),
        last_clicked_pin: 9,
        ..Default::default()
    };
    w.read_world_map_from_save(&saved, &PinNames);
    w.world_map_start_travelling("", "", None);
    assert!(
        w.world_map().primary().unwrap().1.route_after_encounter().is_empty(),
        "no pin at the index"
    );
    // An encounter with no route and no player pin meets nowhere: both lists empty (0x007C7B91 wants both pins).
    let mut w = World::default();
    w.add_world_maps(vec![map("m", vec![pin("a", "a"), pin("b", "b")])]);
    travel_on(&mut w, "m", None);
    assert!(w.world_map_travel("a", 1));
    w.world_map_start_travelling("x", "y", None);
    let (_, map) = w.world_map().primary().expect("map");
    assert!(map.route_before_encounter().is_empty() && map.route_after_encounter().is_empty());
}

/// The journey's own rules beyond the contract's (0x00700990, 0x00700B90, 0x00700A60, 0x00700610).
#[test]
fn the_journeys_steps() {
    struct Case {
        name: &'static str,
        run: fn(&mut World),
        /// The state, whether the transition has begun, the map asked up, and the encounter's area after.
        after: (TravelState, bool, bool, &'static str),
    }
    let cases = [
        Case {
            name: "a start stores the strings over the earlier ones and asks the map up",
            run: |w| {
                w.world_map_start_travelling("first", "a", None);
                w.world_map_start_travelling("ran270ar", "b", None);
            },
            after: (TravelState::ToEncounter, false, true, "ran270ar"),
        },
        Case {
            name: "every pre-transition begins the transition, in any state",
            run: |w| {
                assert!(w.world_map_pre_transition());
                assert!(w.world_map_pre_transition());
                assert!(w.take_raised_now().is_empty(), "no journey: no event");
            },
            after: (TravelState::Idle, true, false, ""),
        },
        Case {
            name: "an encounter with no module goes on to the destination",
            run: |w| {
                w.world_map_start_travelling("ran270ar", "start", None);
                let module = w.module();
                w.destroy(module);
                assert!(w.world_map_pre_transition());
            },
            after: (TravelState::ToDestination, true, true, "ran270ar"),
        },
        Case {
            name: "completing an encounter keeps its area and asks the map up",
            run: |w| {
                w.world_map_start_travelling("ran270ar", "start", None);
                w.world_map_mut().close_screen();
                w.world_map_complete_random_encounter();
            },
            after: (TravelState::ToDestination, false, true, "ran270ar"),
        },
        Case {
            name: "the close ends everything and takes the screen down",
            run: |w| {
                w.world_map_start_travelling("", "", None);
                assert!(w.world_map_pre_transition());
                w.world_map_closed(0);
            },
            after: (TravelState::Idle, false, false, ""),
        },
    ];
    for case in cases {
        let (mut w, _) = campaign();
        (case.run)(&mut w);
        let wm = w.world_map();
        let got = (
            wm.travel_state(),
            wm.transition_begun(),
            wm.screen_asked(),
            wm.encounter().0,
        );
        assert_eq!(got, case.after, "{}", case.name);
    }
}

/// SetLoadKind (0x006C63F0) calls UseWorldMapAsScreen (0x006C6060) at selection time.
/// Starting travel later cannot change the screen already selected for that load.
#[test]
fn starting_travel_does_not_change_an_existing_load_screen() {
    let (mut w, _) = campaign();
    w.set_load_kind(7);
    assert!(!w.loading_screen_is_world_map());
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", None);
    assert!(w.world_map_pre_transition());
    w.take_raised_now();
    // AreaLoadSteps (0x006C8EF0) gates POSTTRANSITION on the chosen screen.
    w.world_map_post_transition();
    assert!(
        w.take_raised_now().is_empty(),
        "a later journey cannot trigger POSTTRANSITION for this load"
    );
    assert!(!w.loading_screen_is_world_map());
}

/// A world whose area load has come to its step 7 (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, +0x74 at 7): the
/// loading mode entered, its routine the area's load steps, the world map the load's screen.
fn at_step_7() -> World {
    let mut w = World::default();
    w.ask_game_load();
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    assert!(w.begin_area_load_steps(), "the loading mode");
    w.area_load_steps_mut().step = crate::world::area::AreaLoadStep::WaitForTravel;
    w.set_world_map_load_screen(true);
    w
}

/// Step 7 of the area load as the frame runs it ([`crate::world::area::area_load_finish`]), with no scripts.
fn run_step_7(w: &mut World) {
    let mut f = crate::scripting::delivery::functions(w);
    crate::world::area::area_load_finish(&mut f.game, &mut Default::default());
}

/// An area load come to its step 7 with the world map its screen, a leg under way, and the movie's last answers (none:
/// no movie). Runs the poll once and gives whether step 7 then holds the load, and whether the movie was told the
/// area is loaded.
fn poll_at_step_7(motion: Option<(bool, bool)>) -> (bool, bool) {
    let mut world = at_step_7();
    let mut t = Tree {
        map_movie: motion.is_some(),
        map_leg: Leg::Sent,
        map_motion: motion,
        ..Default::default()
    };
    travel(&mut t, &mut world, &mut TravelPoll::default(), &mut Vec::new());
    let notified = t
        .invokes
        .iter()
        .any(|c| c.movie == "worldmap" && c.object == "WorldMap" && c.method == "AreaLoadedNotify");
    (world.world_map().holds_load(), notified)
}

/// The load waits on the movie (`GUIWorldMap::PollTravelDone` 0x0072EDC0): no movie or one not travelling is done;
/// travelling and animating holds the load; travelling and no longer animating is told the area is loaded and holds it.
#[test]
fn the_load_waits_on_the_movies_route() {
    let cases = [
        ("no movie", None, (false, false)),
        ("not travelling", Some((false, false)), (false, false)),
        ("not travelling, animating", Some((false, true)), (false, false)),
        ("travelling and animating", Some((true, true)), (true, false)),
        ("travelling, the route drawn", Some((true, false)), (true, true)),
    ];
    for (case, motion, expected) in cases {
        assert_eq!(poll_at_step_7(motion), expected, "{case}");
    }
}

/// While an area load waits at step 7 on the world map's travelling movie, the game shall be paused and the load held
/// before its POSTLOADEXIT; once the movie no longer travels the step shall unpause the game, whoever paused it, and
/// go on to step 8, which ends the steps. [AreaLoadSteps 0x006C8EF0: `SetPaused(1, 0)` at 0x006C922E, `SetPaused(0,
/// 0)` at 0x006C9242, step 8 at 0x006C9250]
#[test]
fn the_held_load_pauses_and_its_release_unpauses() {
    use crate::world::area::AreaLoadStep;
    let mut w = at_step_7();
    w.set_world_map_movie_travelling(true);
    run_step_7(&mut w);
    assert!(w.paused(), "held on the movie");
    assert_eq!(w.area_load_steps().step, AreaLoadStep::WaitForTravel, "held");
    w.set_world_map_movie_travelling(false);
    run_step_7(&mut w);
    assert!(!w.paused(), "let go");
    assert_eq!(w.area_load_steps().step, AreaLoadStep::Idle, "the steps ended");
}

/// The loading mode's leave closes the map it kept as its screen once the load is over, and only that (0x006C5A00).
#[test]
fn the_loads_end_takes_the_map_down() {
    for (case, screen, leg, closes) in [
        ("the map the load's screen", Screen::WorldMap, Leg::Loading, true),
        ("no leg loading", Screen::WorldMap, Leg::None, false),
        ("the map not up", Screen::None, Leg::Loading, false),
    ] {
        let mut t = Tree {
            map_movie: true,
            map_leg: leg,
            ..Default::default()
        };
        t.full_screens.show_and_push(screen);
        let mut w = World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        let mut poll = TravelPoll::default();
        travel(&mut t, &mut w, &mut poll, &mut Vec::new());
        assert_eq!(t.up(screen), screen != Screen::None, "{case}: still loading");
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        travel(&mut t, &mut w, &mut poll, &mut Vec::new());
        assert_eq!(!t.up(screen) && screen != Screen::None, closes, "{case}");
        assert_eq!(t.map_leg, Leg::None, "{case}");
    }
}

/// Without the movie the poll runs the leg itself: the pre-transition once a state while the map is asked up, the
/// close after the leg's load.
#[test]
fn a_journey_runs_without_the_movie() {
    let (mut w, _) = campaign();
    let mut t = Tree::default();
    let mut poll = TravelPoll::default();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("ran270ar", "start", None);
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    assert_eq!(
        w.transition_asked(),
        Some(("ran270ar".to_owned(), "start".to_owned())),
        "the encounter's leg"
    );
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    assert!(w.world_map().transition_begun());
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    assert_eq!(w.world_map().travel_state(), TravelState::Idle, "closed after the load");
    w.world_map_complete_random_encounter();
    w.take_raised_now();
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    let raised: Vec<_> = w.take_raised_now().into_iter().map(|(_, e)| e.kind).collect();
    assert_eq!(raised, [92], "the destination's pre-transition runs once");
}

/// The fallback supplies FinishScene's close once even if both mode changes happen
/// between polls. An area event still queued by the load postpones that close.
#[test]
fn a_leg_without_the_movie_closes_once_after_a_load_between_polls() {
    use crate::scripting::event_types::{area_load, world_map};
    use crate::scripting::events::EventData;
    for queued in [false, true] {
        let (mut w, _) = campaign();
        party_in(&mut w, "camp");
        let mut t = Tree::default();
        let mut poll = TravelPoll::default();
        assert!(w.world_map_travel("camp", REDCLIFFE));
        w.world_map_start_travelling("", "", None);
        w.take_raised_now();
        travel(&mut t, &mut w, &mut poll, &mut Vec::new());
        travel(&mut t, &mut w, &mut poll, &mut Vec::new());
        assert_eq!(t.map_leg, Leg::Sent);
        let sent = w.take_raised_now();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.kind, world_map::PRE_TRANSITION);

        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        party_in(&mut w, "arl100ar_redcliffe_village");
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        if queued {
            let area = w.place(w.hero()).unwrap().area;
            w.add_event_now(area, EventData::new(area_load::POSTLOADEXIT));
            travel(&mut t, &mut w, &mut poll, &mut Vec::new());
            assert_eq!(t.map_leg, Leg::Loading);
            assert!(w.take_raised_now().is_empty());
            w.take_last_queued(area, area_load::POSTLOADEXIT).unwrap();
        }
        travel(&mut t, &mut w, &mut poll, &mut Vec::new());
        travel(&mut t, &mut w, &mut poll, &mut Vec::new());
        assert_eq!(t.map_leg, Leg::None);
        assert_eq!(w.world_map().travel_state(), TravelState::Idle);
        assert!(!w.world_map().transition_begun());
        let closed = w.take_raised_now();
        assert_eq!(closed.len(), 1);
        let (to, e) = &closed[0];
        assert_eq!(
            (*to, e.kind, e.data.ints()),
            (w.module(), world_map::CLOSED, [1].as_slice())
        );
    }
}

/// A cancelled leg already delivered WorldMapClosed(0). Leaving the load must not
/// send a second close that tells the module the party travelled.
#[test]
fn a_cancelled_leg_without_the_movie_does_not_close_again_at_load_end() {
    use crate::scripting::event_types::world_map;
    let (mut w, _) = campaign();
    let mut t = Tree::default();
    let mut poll = TravelPoll::default();
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", None);
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    assert_eq!(t.map_leg, Leg::Loading);
    w.take_raised_now();
    w.world_map_closed(0);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
    travel(&mut t, &mut w, &mut poll, &mut Vec::new());
    assert_eq!(t.map_leg, Leg::None);
    let closed = w.take_raised_now();
    assert_eq!(closed.len(), 1);
    assert_eq!(
        (closed[0].1.kind, closed[0].1.data.ints()),
        (world_map::CLOSED, [0].as_slice())
    );
}

/// The movie's messages, each taken whatever it changes; a click past the pins begins nothing.
#[test]
fn the_movies_messages_are_taken() {
    let (mut w, _) = campaign();
    let mut t = Tree::default();
    let mut log = Vec::new();
    let mut f = crate::scripting::delivery::functions(&mut w);
    for message in [
        "GameModeController.AreaTransition camp 9",
        "WorldMap.WorldMapSwapMaps",
        "WorldMap.WorldMapPreTransition",
        "WorldMap.WorldMapClosed 1",
    ] {
        assert!(message_with(message, &mut t, &mut f.game, &mut log), "{message}");
    }
    assert!(!message_with("WorldMap.Other", &mut t, &mut f.game, &mut log));
    assert_eq!(w.world_map().last_clicked_pin(), 0, "no pin at 9");
}

/// The movie's view of the primary map: its pins in order with their statuses, the player pin's area, the journey's
/// state and route.
#[test]
fn the_movie_reads_the_primary_map() {
    let (mut w, c) = campaign();
    assert!(WorldMapView::of(&WorldMap::default(), &|_| String::new(), |_| String::new()).is_none());
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_start_travelling("", "", None);
    w.world_map_mut().set_pin_status(c.pins[LOTHERING], PinStatus(5), false);
    let view = WorldMapView::of(w.world_map(), &|id| format!("text {id}"), |kind| {
        format!("picture {kind}")
    })
    .unwrap();
    assert_eq!(
        (view.map_tag.as_str(), view.kind, view.resource.as_str()),
        ("wm_wow", 7, "picture 7")
    );
    let states: Vec<_> = view.pins.iter().map(|p| (p.tag.as_str(), p.state)).collect();
    assert_eq!(
        states,
        [("wml_wow_camp", 2), ("wml_wow_lothering", 5), ("wml_wow_redcliffe", 2)]
    );
    assert_eq!(view.pins[CAMP].name, "text 1");
    assert_eq!((view.player_area.as_str(), view.travel_status), ("camp", 2));
    assert_eq!(view.after, CAMP_TO_REDCLIFFE);
}

/// MapObject::RegisterObjects (0x007C63C0) registers in file order, after the tag matches.
/// Saved ids can exchange places across both maps and pins without changing that order.
#[test]
fn swapped_world_map_and_pin_ids_survive_a_save_and_load() {
    let mut w = World::default();
    w.add_world_maps(vec![
        map("one", vec![pin("a", "first"), pin("b", "second")]),
        map("two", vec![pin("c", "other")]),
    ]);
    let [one, two, a, b, c] = ["one", "two", "a", "b", "c"].map(|tag| w.by_tag(tag, 0).unwrap());
    w.set_world_map_primary(one);
    w.set_world_map_secondary(two);
    w.world_map_mut().set_player_location(one, a);
    let mut save = w.world_map_for_save();
    save.maps[0].id = Some(two);
    save.maps[1].id = Some(one);
    save.maps[0].pins[0].id = Some(b);
    save.maps[0].pins[1].id = Some(a);
    let expected = save.clone();
    save.maps[0].pins.reverse();
    save.maps.reverse();
    w.read_world_map_from_save(&save, &PinNames);

    for (tag, id) in [("one", two), ("two", one), ("a", b), ("b", a), ("c", c)] {
        assert_eq!(w.tagged(tag), [id]);
        assert_eq!(w.get(id).unwrap().tag, tag);
    }
    assert_eq!(w.world_map().pin(b).unwrap().map(), two);
    assert_eq!(w.world_map().pin(c).unwrap().map(), one);
    assert_eq!(w.world_map().primary().unwrap().1.player(), Some(b));
    assert_eq!(w.world_map_for_save(), expected);
}

/// AddObjectWithId (0x004D6610) resolves a conflict in the requested pool, and missing
/// or unset ids from the first pool. A map cannot evict an existing object.
#[test]
fn occupied_and_unset_world_map_ids_get_free_ids_in_their_pools() {
    let (mut w, _) = campaign();
    let mut save = w.world_map_for_save();
    let module = w.module();
    let high = 0x8000_0100;
    let next = w.id_cursors()[0] + 1;
    save.maps[0].id = Some(module);
    save.maps[0].pins[CAMP].id = Some(high);
    save.maps[0].pins[LOTHERING].id = Some(high);
    save.maps[0].pins[REDCLIFFE].id = None;
    w.read_world_map_from_save(&save, &PinNames);
    let (id, map) = w.world_map().primary().unwrap();
    assert_eq!(id, next);
    assert_eq!(map.pins(), [high, high + 1, next + 1]);
    assert_eq!(w.module(), module);
    assert_eq!(
        w.get(module).unwrap().kind,
        crate::world::state::object::ObjectType::Module
    );
    assert_eq!(w.by_tag("wml_wow_lothering", 0), Some(high + 1));
    assert_eq!(w.by_tag("wml_wow_redcliffe", 0), Some(next + 1));
}

/// A pin's load from a save (0x007F7090): the name only where the save has one, the once byte only where the save has
/// it, the flash as saved, `LastState` and `State` as saved with no status rule run.
#[test]
fn a_pins_load_takes_what_the_save_has() {
    let (mut w, c) = campaign();
    w.world_map_mut()
        .set_pin_status(c.pins[LOTHERING], PinStatus::ACTIVE, false);
    let mut save = w.world_map_for_save();
    let saved_pin = &mut save.maps[0].pins[LOTHERING];
    saved_pin.name = None;
    saved_pin.activated_once = None;
    saved_pin.recently_activated = false;
    saved_pin.last_state = Some(6);
    let (mut loaded, c) = campaign();
    loaded.world_map_mut().set_pin_name(c.pins[LOTHERING], 77);
    loaded.read_world_map_from_save(&save, &PinNames);
    let p = loaded.world_map().pin(c.pins[LOTHERING]).expect("pin");
    assert_eq!(p.name(), 77, "no saved name keeps the pin's");
    assert!(!p.activated_once(), "no saved byte keeps the pin's");
    assert!(!p.recently_activated());
    assert_eq!((p.status(), p.last_state()), (PinStatus::ACTIVE, PinStatus(6)));
    // A schema without LastState or ActivatedPreviously keeps the installed values.
    let mut older = loaded.world_map_for_save();
    let old_pin = &mut older.maps[0].pins[LOTHERING];
    old_pin.last_state = None;
    old_pin.activated_once = None;
    loaded
        .world_map_mut()
        .set_pin_status(c.pins[LOTHERING], PinStatus::NOT_ACTIVE, false);
    loaded
        .world_map_mut()
        .set_pin_status(c.pins[LOTHERING], PinStatus::ACTIVE, false);
    loaded.read_world_map_from_save(&older, &PinNames);
    let p = loaded.world_map().pin(c.pins[LOTHERING]).unwrap();
    assert_eq!(p.last_state(), PinStatus::NOT_ACTIVE);
    assert!(p.activated_once());
    // Of two pins of a saved tag the last takes the save (`FindPinByTag` 0x007C6110).
    let mut w = World::default();
    w.add_world_maps(vec![map("twin", vec![pin("p", "a"), pin("p", "b")])]);
    let saved = SavedWorldMap {
        maps: vec![paragon_formats::save::SavedMap {
            tag: "twin".into(),
            pins: vec![paragon_formats::save::SavedPin {
                id: None,
                tag: "p".into(),
                status: 4,
                last_state: Some(4),
                recently_activated: false,
                activated_once: None,
                name: None,
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    w.read_world_map_from_save(&saved, &PinNames);
    let twin = w.by_tag("twin", 0).expect("map");
    let statuses: Vec<_> = w.world_map().pins_of(twin).map(|(_, p)| p.status().0).collect();
    assert_eq!(statuses, [2, 4]);
    // A saved tag of another case names no map (`FindMapByName` compares exactly).
    let saved = SavedWorldMap {
        primary: "TWIN".into(),
        ..Default::default()
    };
    w.read_world_map_from_save(&saved, &PinNames);
    assert!(w.world_map().primary().is_none());
    // A saved empty area names a pin of an empty area (`SetPlayerLocationByArea` 0x007C5D60 is called whatever the
    // string, 0x007C8114); a saved pin whose tag the map lacks is passed by.
    let mut w = World::default();
    w.add_world_maps(vec![map("m", vec![pin("named", "somewhere"), pin("blank", "")])]);
    let saved = SavedWorldMap {
        maps: vec![paragon_formats::save::SavedMap {
            tag: "m".into(),
            pins: vec![paragon_formats::save::SavedPin {
                id: None,
                tag: "not_on_the_map".into(),
                status: 6,
                last_state: Some(6),
                recently_activated: true,
                activated_once: Some(true),
                name: Some(paragon_formats::plot::LocalisedString {
                    strref: 9,
                    text: String::new(),
                }),
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    w.read_world_map_from_save(&saved, &PinNames);
    let m = w.by_tag("m", 0).expect("map");
    assert_eq!(
        w.world_map().map(m).unwrap().player(),
        Some(w.by_tag("blank", 0).unwrap())
    );
    assert!(
        w.world_map()
            .pins_of(m)
            .all(|(_, p)| p.status() == PinStatus::ACTIVE && !p.recently_activated())
    );
    // A flash a save left on stays on through a suppressed first activation (0x0066DA2C sets the once byte; the flash
    // is only ever set).
    let (mut w, c) = campaign();
    let mut save = w.world_map_for_save();
    save.maps[0].pins[LOTHERING].recently_activated = true;
    save.maps[0].pins[LOTHERING].activated_once = Some(false);
    w.read_world_map_from_save(&save, &PinNames);
    w.world_map_mut()
        .set_pin_status(c.pins[LOTHERING], PinStatus::ACTIVE, true);
    let p = w.world_map().pin(c.pins[LOTHERING]).unwrap();
    assert!(p.recently_activated() && p.activated_once());
}

/// The route starts from the first pin of the start's tag on the map (`FindPinIndexByTag` 0x007C5F40, compared
/// exactly); the map's trail naming a tag no pin has links nothing and leaves the routes as they are
/// (`ResolveRouteConnections` 0x007C5FF0).
#[test]
fn the_route_starts_from_the_first_pin_of_the_starts_tag() {
    let mut w = World::default();
    w.add_world_maps(vec![MapDef {
        trails: vec![
            trail("s", "goal", &[(1, 1)]),
            trail("S", "goal", &[(2, 2)]),
            trail("goal", "nowhere", &[(3, 3)]),
        ],
        ..map(
            "m",
            vec![
                pin("s", "first"),
                pin("S", "other"),
                pin("s", "second"),
                pin("goal", "goal"),
            ],
        )
    }]);
    let m = travel_on(&mut w, "m", None);
    let pins: Vec<u32> = w.world_map().pins_of(m).map(|(id, _)| id).collect();
    for (case, start, expected) in [
        ("the first pin of the tag", pins[2], vec![(1.0, 1.0)]),
        ("another case is another tag", pins[1], vec![(2.0, 2.0)]),
    ] {
        assert!(w.world_map_travel("first", 3));
        w.world_map_start_travelling("", "", Some(start));
        assert_eq!(
            w.world_map().primary().unwrap().1.route_after_encounter(),
            expected,
            "{case}"
        );
    }
}

/// CVirtualMachineCommands (0x00664EB0 through 0x006651C0, 0x0066DC90) pop arguments in order and
/// push nothing. Only commands using GetWorldMap (0x005D57E0) require the module.
#[test]
fn the_world_map_commands_pop_their_arguments() {
    struct Case {
        name: &'static str,
        command: u16,
        /// The cells, the first the first popped, and the argument count.
        cells: fn(&World) -> Vec<Value>,
        args: u8,
        /// Whether the command acts with no module.
        without_module: bool,
        /// What it changed, read after it ran.
        changed: fn(&World) -> bool,
    }
    let cases = [
        Case {
            name: "SetWorldMapLocationStatus(pin, status)",
            command: SET_WORLD_MAP_LOCATION_STATUS,
            cells: |w| vec![Value::Object(w.by_tag("wml_wow_lothering", 0).unwrap()), Value::Int(2)],
            args: 2,
            without_module: true,
            changed: |w| {
                let p = w.world_map().pin(w.by_tag("wml_wow_lothering", 0).unwrap()).unwrap();
                p.status() == PinStatus::ACTIVE && p.recently_activated()
            },
        },
        Case {
            name: "SetWorldMapLocationStatus(pin, status, suppress)",
            command: SET_WORLD_MAP_LOCATION_STATUS,
            cells: |w| {
                vec![
                    Value::Object(w.by_tag("wml_wow_lothering", 0).unwrap()),
                    Value::Int(2),
                    Value::Int(7),
                ]
            },
            args: 3,
            without_module: true,
            changed: |w| {
                let p = w.world_map().pin(w.by_tag("wml_wow_lothering", 0).unwrap()).unwrap();
                p.status() == PinStatus::ACTIVE && !p.recently_activated()
            },
        },
        Case {
            name: "SetWorldMapPlayerLocation(map, pin)",
            command: SET_WORLD_MAP_PLAYER_LOCATION,
            cells: |w| {
                vec![
                    Value::Object(w.by_tag("wm_wow", 0).unwrap()),
                    Value::Object(w.by_tag("wml_wow_redcliffe", 0).unwrap()),
                ]
            },
            args: 2,
            without_module: true,
            changed: |w| w.world_map().primary().unwrap().1.player() == w.by_tag("wml_wow_redcliffe", 0),
        },
        Case {
            name: "SetWorldMapGuiStatus(status)",
            command: SET_WORLD_MAP_GUI_STATUS,
            cells: |_| vec![Value::Int(-3)],
            args: 1,
            without_module: false,
            changed: |w| w.world_map().gui_status() == -3,
        },
        Case {
            name: "SetWorldMapLocationLocName(pin, strref)",
            command: SET_WORLD_MAP_LOCATION_LOC_NAME,
            cells: |w| vec![Value::Object(w.by_tag("wml_wow_camp", 0).unwrap()), Value::Int(-2)],
            args: 2,
            without_module: true,
            changed: |w| w.world_map().pin(w.by_tag("wml_wow_camp", 0).unwrap()).unwrap().name() == (-2i32) as u32,
        },
        Case {
            name: "SetWorldMapPrimary(map)",
            command: SET_WORLD_MAP_PRIMARY,
            cells: |_| vec![Value::Object(OBJECT_INVALID)],
            args: 1,
            without_module: false,
            changed: |w| w.world_map().primary().is_none(),
        },
        Case {
            name: "SetWorldMapSecondary(map)",
            command: SET_WORLD_MAP_SECONDARY,
            cells: |w| vec![Value::Object(w.by_tag("wm_wow", 0).unwrap())],
            args: 1,
            without_module: false,
            changed: |w| w.world_map().secondary().is_some(),
        },
        Case {
            name: "OpenPrimaryWorldMap()",
            command: OPEN_PRIMARY_WORLD_MAP,
            cells: |_| vec![],
            args: 0,
            without_module: false,
            changed: |w| w.world_map().screen_asked(),
        },
        Case {
            name: "WorldMapStartTravelling(area, waypoint)",
            command: WORLD_MAP_START_TRAVELLING,
            cells: |_| vec![Value::String("ran270ar".into()), Value::String("start".into())],
            args: 2,
            without_module: false,
            changed: |w| w.world_map().encounter() == ("ran270ar", "start"),
        },
        Case {
            name: "WorldMapStartTravelling(area, waypoint, pin)",
            command: WORLD_MAP_START_TRAVELLING,
            cells: |w| {
                vec![
                    Value::String(String::new().into()),
                    Value::String(String::new().into()),
                    Value::Object(w.by_tag("wml_wow_lothering", 0).unwrap()),
                ]
            },
            args: 3,
            without_module: false,
            changed: |w| w.world_map().primary().unwrap().1.route_after_encounter() == [(8.0, 8.0), (9.0, 9.0)],
        },
        Case {
            name: "WorldMapStartTravelling(area, waypoint, a map, no pin)",
            command: WORLD_MAP_START_TRAVELLING,
            cells: |w| {
                vec![
                    Value::String(String::new().into()),
                    Value::String(String::new().into()),
                    Value::Object(w.by_tag("wm_wow", 0).unwrap()),
                ]
            },
            args: 3,
            without_module: false,
            changed: |w| w.world_map().primary().unwrap().1.route_after_encounter() == CAMP_TO_REDCLIFFE,
        },
        Case {
            name: "WorldMapCompleteRandomEncounter()",
            command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
            cells: |_| vec![],
            args: 0,
            without_module: false,
            changed: |w| w.world_map().travel_state() == TravelState::ToDestination,
        },
    ];
    for case in cases {
        for module in [true, false] {
            let (mut w, _) = campaign();
            assert!(w.world_map_travel("camp", REDCLIFFE));
            if !module {
                let id = w.module();
                w.destroy(id);
            }
            let cells = (case.cells)(&w);
            let stack = command(&mut w, case.command, &cells, case.args);
            assert_eq!(stack, Ok(Vec::new()), "{}: pushes nothing", case.name);
            let acts = module || case.without_module;
            assert_eq!((case.changed)(&w), acts, "{}, module {module}", case.name);
            if !cells.is_empty() {
                let wrong = vec![Value::Float(0.0); cells.len()];
                assert!(
                    command(&mut w, case.command, &wrong, case.args).is_err(),
                    "{}: a wrong cell",
                    case.name
                );
            }
        }
    }
    // ClosePrimaryWorldMap takes the map down, with the module alone.
    let (mut w, _) = campaign();
    w.world_map_mut().open_screen();
    assert_eq!(command(&mut w, CLOSE_PRIMARY_WORLD_MAP, &[], 0), Ok(Vec::new()));
    assert!(!w.world_map().screen_asked());
    // OpenPrimaryWorldMap asks no primary map (0x006FFF40 sends the message whatever the map).
    let mut w = World::default();
    assert_eq!(command(&mut w, OPEN_PRIMARY_WORLD_MAP, &[], 0), Ok(Vec::new()));
    assert!(w.world_map().screen_asked());
    // Each call is a request of its own, as each sends its message: an open after an open carried out (the player
    // having closed the map meanwhile) asks again.
    assert_eq!(w.world_map_mut().take_screen_request(), Some(true));
    assert_eq!(w.world_map().screen_request(), None);
    assert_eq!(command(&mut w, OPEN_PRIMARY_WORLD_MAP, &[], 0), Ok(Vec::new()));
    assert_eq!(command(&mut w, CLOSE_PRIMARY_WORLD_MAP, &[], 0), Ok(Vec::new()));
    assert_eq!(w.world_map_mut().take_screen_request(), Some(true));
    assert_eq!(w.world_map_mut().take_screen_request(), Some(false));
    assert_eq!(w.world_map().screen_request(), None);
}

/// While the world map is up, its movie shall read the status a script last set, the index of the pin last clicked and
/// each pin's first-activation mark as the game holds them, and a mark the movie writes back clear stays clear.
/// [`WorldMap`'s attributes GUIStatus +0x98 and LastClickedPinIndex +0xB8, both unsigned and 0 in a new map;
/// `MapLocation`'s RecentlyActivated +0x1A8, set by `SetStatus` 0x0066DA00]
#[test]
fn the_movie_reads_the_status_the_last_pin_and_a_pins_first_activation() {
    let (mut w, c) = campaign();
    let read = |w: &World, path: &str| {
        let t = Tree {
            worldmap: WorldMapView::of(w.world_map(), &|_| String::new(), |_| String::new()).unwrap(),
            ..Default::default()
        };
        t.get(path).unwrap()
    };
    let flash = |w: &World, pin: usize| read(w, &format!("WorldMap.PrimaryMap.Locations.{pin}.RecentlyActivated"));
    assert_eq!(read(&w, "WorldMap.GUIStatus"), "0", "a new map's, not a fixed 2");
    w.world_map_mut().set_gui_status(1);
    assert!(w.world_map_travel("camp", REDCLIFFE));
    w.world_map_mut()
        .set_pin_status(c.pins[LOTHERING], PinStatus::ACTIVE, false);
    assert_eq!(read(&w, "WorldMap.GUIStatus"), "1");
    assert_eq!(read(&w, "WorldMap.LastClickedPinIndex"), REDCLIFFE.to_string());
    assert_eq!((flash(&w, LOTHERING).as_str(), flash(&w, CAMP).as_str()), ("1", "0"));
    w.world_map_mut().set_pin_recently_activated(c.pins[LOTHERING], false);
    assert_eq!(flash(&w, LOTHERING), "0");
}

/// `GameModeLoading::AreaLoadSteps` 0x006C8EF0 polls again while step 7 waits, and `GUIWorldMap::PollTravelDone`
/// 0x0072EDC0 invokes `AreaLoadedNotify` at every poll that finds the movie travelling and no longer animating, on the
/// same leg too: each answer the host asks is polled once.
#[test]
fn the_poll_tells_area_loaded_at_each_poll_while_the_load_waits() {
    let mut world = at_step_7();
    let mut t = Tree {
        map_movie: true,
        map_leg: Leg::Sent,
        ..Default::default()
    };
    let mut poll = TravelPoll::default();
    let mut told = Vec::new();
    for motion in [Some((true, false)), Some((true, false)), None] {
        assert!(world.world_map_load_waits());
        t.map_motion = motion;
        travel(&mut t, &mut world, &mut poll, &mut Vec::new());
        told.push(
            t.invokes
                .drain(..)
                .filter(|c| c.movie == "worldmap" && c.object == "WorldMap" && c.method == "AreaLoadedNotify")
                .count(),
        );
    }
    assert_eq!(told, [1, 1, 0], "an answer polled once, none without one");
}

/// `WorldMap::HandleMessage_WorldMapClosedMessage` (0x00700610) ends the journey without emitting a synthetic
/// `ClosePrimaryWorldMap` screen request, so follow-up screens opened by the `WORLD_MAP_CLOSED` handler are not
/// closed on the next frame.
#[test]
fn world_map_closed_clears_screen_asked_without_pushing_close_request() {
    let (mut w, _) = campaign();
    w.world_map_start_travelling("", "", None);
    assert_eq!(w.world_map_mut().take_screen_request(), Some(true));
    assert_eq!(w.world_map().screen_request(), None);

    w.world_map_closed(1);
    assert!(!w.world_map().screen_asked());
    assert_eq!(
        w.world_map().screen_request(),
        None,
        "WorldMapClosedMessage must not push a synthetic HideFullScreenGUIMessage request"
    );
}

/// `WorldMap::StartTravelling` (0x00700990) calls `OpenPrimaryWorldMap` only when `Screen::WorldMap` is not already
/// shown (`!ui->shown`).
#[test]
fn world_map_start_travelling_requests_screen_only_when_not_already_shown() {
    let (mut w, _) = campaign();
    w.interface_mut().gui_shown.insert(Screen::WorldMap.id());
    w.world_map_start_travelling("", "", None);
    assert!(w.world_map().screen_asked());
    assert_eq!(
        w.world_map().screen_request(),
        None,
        "already shown: no redundant SetFullScreenGUIMessage(WorldMap)"
    );

    w.interface_mut().gui_shown.remove(&Screen::WorldMap.id());
    w.world_map_start_travelling("", "", None);
    assert!(w.world_map().screen_asked());
    assert_eq!(w.world_map_mut().take_screen_request(), Some(true));
}
