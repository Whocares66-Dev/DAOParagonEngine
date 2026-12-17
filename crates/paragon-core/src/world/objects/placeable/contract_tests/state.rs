//! A placeable's state change (`ForScript_SetPlaceableState` 0x0074F9D0) as a script's SetPlaceableState, a use's
//! answer, a model's arrival, a conversation's release and a load make it: what is stored, the transition asked of the
//! model, the transition byte, the interactive byte, the labels, and the dead placeable removed.

use super::*;
use crate::conversation::scene_objects;
use crate::scripting::commands::names::SET_PLACEABLE_STATE;
use crate::world::objects::placeable::for_script_set_placeable_state;
use crate::world::objects::placeable::set_placeable_state;
use crate::world::objects::placeables::on_model_ready;
use crate::world::objects::placeables::placeable_on_item_added;

/// When a script runs SetPlaceableState(o, s), the script command shall immediately pop the object, then the state, and
/// give the state to a placeable alone. [SETPLACEABLESTATE 0x0065EE60: 0x0065EE6D, 0x0065EE8C, 0x0065EEA6, 0x0065EEB1,
/// 0x0065EEB6]
#[test]
fn set_placeable_state_takes_the_object_then_the_state_and_sets_a_placeable_alone() {
    let mut w = World::default();
    let area = area_of(&mut w);
    let (a, b) = (made_in(&mut w, area), made_in(&mut w, area));
    w.model_state_mut(a).unwrap().appearance = 1;
    w.model_state_mut(b).unwrap().appearance = 1;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = 1;
    let module = w.module();
    let set = |w: &mut World, o: u32, s: i32| {
        call_with(
            w,
            Some(&Looping),
            OBJECT_INVALID,
            SET_PLACEABLE_STATE,
            &[Value::Object(o), Value::Int(s)],
        )
    };
    for o in [c, area, module, OBJECT_INVALID] {
        assert_eq!(set(&mut w, o, 1), [], "object {o}: the script runs on");
    }
    assert!([c, area, module].iter().all(|&o| w.placeable(o).is_none()));
    set(&mut w, b, 2);
    assert_eq!(
        (stored(&w, a), stored(&w, b)),
        (0, 2),
        "the first argument is the placeable"
    );
}

/// When SetPlaceableState gives a placeable a state, the placeable shall immediately store it, 0 for a state at or past
/// its table's rows, and with no state table keep its state. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074F9DB,
/// 0x0074FB10, 0x0074FB20]
#[test]
fn a_state_set_is_stored_at_once_and_one_past_the_rows_is_0() {
    struct Case {
        name: &'static str,
        appearance: i32,
        from: i32,
        to: i32,
        instant: bool,
        stored: i32,
    }
    const fn row(name: &'static str, appearance: i32, from: i32, to: i32, instant: bool, stored: i32) -> Case {
        Case {
            name,
            appearance,
            from,
            to,
            instant,
            stored,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("a state of the table", 1, 0, 3, false, 3),
        row("the row count itself", 1, 3, 4, false, 0),
        row("far past the rows", 1, 1, 50, false, 0),
        row("no state table", 9, 0, 2, false, 0),
        row("no state table, at once", 9, 0, 2, true, 0),
        row("no state table keeps one past any count", 9, 7, 1, true, 7),
    ];
    for case in cases {
        let mut w = World::default();
        let p = standing(&mut w, case.appearance, case.from);
        for_script_set_placeable_state(&mut functions(&mut w, &FourStates, None).game, p, case.to, case.instant);
        assert_eq!(stored(&w, p), case.stored, "{}", case.name);
    }
    // The script command answers it before it returns.
    let (mut w, p, _) = stage(DOOR, CLOSED);
    set_state(&mut w, p, OPENED);
    assert_eq!(state(&mut w, p), Value::Int(OPENED));
    set_state(&mut w, p, STATES);
    assert_eq!(state(&mut w, p), Value::Int(0), "past the rows");
}

/// When a placeable's state changes not at once, the placeable shall immediately ask its model for the transition
/// [old][new] with the new state's idle after it. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074FA1F, 0x0074FA3E]
#[test]
fn a_state_change_asks_the_model_for_the_transition_from_the_old_state() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let set =
        |w: &mut World, s: i32| for_script_set_placeable_state(&mut functions(w, &FourStates, None).game, p, s, false);
    set(&mut w, 1);
    assert_eq!(look(&w, p), Some(Look::Transition { from: 0, to: 1 }));
    set(&mut w, 3);
    assert_eq!(look(&w, p), Some(Look::Transition { from: 1, to: 3 }));
}

/// ForScript_SetPlaceableState (0x0074F9D0) can change the next row without
/// playing anything. Only an immediate change plays a non-looping destination.
#[test]
fn a_clipless_change_only_files_a_looping_destination() {
    use crate::animation::play::Played;
    use crate::animation::playing::PlayingRows;
    use crate::world::game::PlaceableTransition;

    struct States;
    impl Data for States {
        fn placeable_state_count(&self, _: i32) -> Option<i32> {
            Some(3)
        }
        fn placeable_transition(&self, _: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
            (from == to).then_some(PlaceableTransition {
                animation: 30 + to,
                tree_loops: None,
            })
        }
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 0 && column == "Type" && row == 31).then_some(1)
        }
        fn animation_step_length(&self, _: &World, _: u32, _: i32) -> i32 {
            1000
        }
    }

    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let rows = w.insert_part(p, PlayingRows::default()).unwrap();
    rows.play(30, None);
    words(&mut w, p).set_transition_playing(true);
    for state in [1, 2] {
        for_script_set_placeable_state(&mut functions(&mut w, &States, None).game, p, state, false);
        let rows = w.playing_rows(p).unwrap();
        assert_eq!((rows.current(), rows.next()), (30, 31));
        assert!(transition_playing(&w, p));
        assert!(w.take_told::<Played>().is_empty());
    }
    for_script_set_placeable_state(&mut functions(&mut w, &States, None).game, p, 2, true);
    let plays = w.take_told::<Played>();
    assert_eq!(plays.len(), 1);
    assert_eq!((plays[0].row, plays[0].blend), (32, 5.0));
}

/// SetPlaceableState compares the low 16 bits at 0x0074F9ED. Naming the current state produces no
/// transition, no labels, no interactive byte. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074F9F0, 0x0074F9F7;
/// SETPLACEABLESTATE 0x0065EEAC]
#[test]
fn the_same_state_set_by_a_script_changes_nothing() {
    for (held, requested) in [(0, 0), (2, 2), (2, 0x1_0002)] {
        let mut w = World::default();
        let p = standing(&mut w, 1, held);
        for_script_set_placeable_state(&mut functions(&mut w, &FourStates, None).game, p, requested, false);
        assert_eq!(state(&mut w, p), Value::Int(held));
        assert_eq!(
            (look(&w, p), labels(&w, p), interactive_byte(&w, p)),
            (None, (None, None), 1),
            "state {held}, requested {requested}"
        );
    }
    let (mut w, p, _) = stage(DOOR, OPENED);
    call(&mut w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(OPENED)]);
    assert_eq!(look(&w, p), None, "the script command passes the at-once flag clear");
}

/// When a placeable's transition does not loop, the placeable shall immediately set its transition byte; a looping one
/// shall clear it, and no transition leave it. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074FA37, 0x0074FA4D,
/// 0x0074FA5B, 0x0074FA66, 0x0074FA78; IsAnimationLooping 0x00A5E940: 0x00A5E966, 0x00A5E9AA]
#[test]
fn a_transition_that_does_not_loop_sets_the_transition_byte() {
    #[rustfmt::skip]
    let cases = [
        ("a tree node that does not loop sets it", 0, 1, false, true),
        ("no tree: the table's Type bit 0 loops and clears it", 1, 2, true, false),
        ("a tree with no node: Type bit 0 loops and clears it", 2, 0, true, false),
        ("a row with no AnimName never loops, its node aside", 2, 1, false, true),
        ("no transition leaves it set", 1, 0, true, true),
        ("no transition leaves it clear", 1, 0, false, false),
    ];
    for (name, from, to, before, after) in cases {
        let mut w = World::default();
        let p = standing(&mut w, 1, from);
        words(&mut w, p).set_transition_playing(before);
        call_with(
            &mut w,
            Some(&Looping),
            OBJECT_INVALID,
            SET_PLACEABLE_STATE,
            &[Value::Object(p), Value::Int(to)],
        );
        assert_eq!(transition_playing(&w, p), after, "{}", name);
    }
}

/// Whenever a placeable's transition byte is set or its interactive byte is clear, the placeable shall answer not
/// usable now. [IsUsableNow 0x00750F90: 0x00750F9F, 0x00750FA2]
#[test]
fn a_placeable_is_usable_now_only_interactive_and_out_of_a_transition() {
    #[rustfmt::skip]
    let cases = [("interactive, no transition", 1, false, true), ("interactive, in a transition", 1, true, false), ("not interactive", 0, false, false), ("not interactive, in a transition", 0, true, false)];
    for (case, interactive, playing, usable) in cases {
        let (mut w, p) = made_of(1);
        standing_of(&mut w, p).interaction.interactive = interactive != 0;
        words(&mut w, p).set_transition_playing(playing);
        assert_eq!(usable_now(&w, p), usable, "{case}");
    }
    let (mut w, p, _) = stage(DOOR, CLOSED);
    set_state(&mut w, p, OPENED);
    assert!(!usable_now(&w, p), "closed to opened does not loop");
    super::super::placeable_animation_done(&mut w, &DOORS, p);
    assert!(usable_now(&w, p), "its end");
    set_state(&mut w, p, CLOSED);
    assert!(usable_now(&w, p), "opened to closed loops");
}

/// When a placeable's state changes to one that offers neither action of the raw row, the placeable shall immediately
/// clear its interactive byte, and a state offering one shall leave the byte as it was. [ForScript_SetPlaceableState
/// 0x0074F9D0: 0x0074FB8E..0x0074FBA1; PlaceableStateTable::GetAction 0x00A3BAE0]
#[test]
fn a_state_with_no_action_clears_the_interactive_byte_and_one_with_an_action_leaves_it() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let set =
        |w: &mut World, s: i32| for_script_set_placeable_state(&mut functions(w, &FourStates, None).game, p, s, false);
    for (state, interactive, case) in [
        (1, 1, "Action1 alone"),
        (2, 0, "no action"),
        (0, 0, "Action0 does not make it interactive again"),
    ] {
        set(&mut w, state);
        assert_eq!(interactive_byte(&w, p), interactive, "{case}");
        if interactive == 0 {
            assert!(!usable_now(&w, p), "{case}");
        }
    }
    // The raw row is read, not GetAction's plot rule: a plot placeable offering only Destroy stays interactive.
    let mut w = World::default();
    let plot = standing(&mut w, 1, 0);
    standing_of(&mut w, plot).protection.plot = true;
    for_script_set_placeable_state(&mut functions(&mut w, &FourStates, None).game, plot, 3, false);
    assert_eq!(super::super::placeable_action(&w, &FourStates, plot, 0), 0);
    assert_eq!(interactive_byte(&w, plot), 1);
    // SetObjectInteractive (0x0069BA70) ends the marker too. An item added restores
    // interactivity (OnItemAdded 0x0074BE00), while changing back to CLOSED cannot.
    let (mut w, p, _) = stage(CHEST, CLOSED);
    stale_marker(&mut w, p);
    for state in [DESTROYED, CLOSED] {
        set_state(&mut w, p, state);
        assert!(!interactive(&w, p));
        assert_eq!(markers(&w, p), 0);
    }
    placeable_on_item_added(&mut doors(&mut w).game, p);
    assert!(interactive(&w, p));
}

/// When a placeable's state changes, the placeable shall immediately make its two action labels again from the new
/// state's actions, the enabled texts. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074FBAA; RefreshActionLabels
/// 0x0074C760]
#[test]
fn a_state_change_makes_the_labels_again_with_the_enabled_texts() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let set =
        |w: &mut World, s: i32| for_script_set_placeable_state(&mut functions(w, &FourStates, None).game, p, s, false);
    set(&mut w, 1);
    assert_eq!(labels(&w, p), (Some(String::new()), Some("s20".into())));
    set(&mut w, 0);
    assert_eq!(
        labels(&w, p),
        (Some("s10".into()), Some(String::new())),
        "StrRef, not DisabledStrRef"
    );
    // statecnt_door's own texts: UNLOCK by a string reference, OPEN by its label.
    let data = crate::test_support::Fixture::default()
        .tables(
            crate::test_support::TableRows::default()
                .int(100, "StrRef", 3, 555)
                .int(100, "StrRef", crate::test_support::ANY, 0)
                .text(100, "Label", 1, "Open"),
        )
        .strings(crate::test_support::Strings::default().string(555, "Unlock"))
        .placeables(door_rows());
    let (mut w, door) = made_of(1);
    set_placeable_state(&mut functions(&mut w, &data, None).game, door, 1);
    assert_eq!(labels(&w, door), (Some("Unlock".into()), Some(String::new())));
    set_placeable_state(&mut functions(&mut w, &data, None).game, door, 0);
    assert_eq!(labels(&w, door), (Some("?Open".into()), Some(String::new())));
}

/// When a placeable's state is applied at once, the placeable shall immediately play the state's idle with no
/// transition, apply a state it already holds again and leave its transition byte. [ForScript_SetPlaceableState
/// 0x0074F9D0: 0x0074F9F2, 0x0074FA2C, 0x0074FA8D, 0x0074FA9E]
#[test]
fn a_state_applied_at_once_plays_its_idle_and_applies_the_same_state_again() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let apply =
        |w: &mut World, s: i32| for_script_set_placeable_state(&mut functions(w, &FourStates, None).game, p, s, true);
    apply(&mut w, 0);
    assert_eq!(
        (stored(&w, p), labels(&w, p).0.as_deref()),
        (0, Some("s10")),
        "the same state applied again"
    );
    apply(&mut w, 1);
    assert_eq!(look(&w, p), Some(Look::Idle { state: 1 }));
    assert!(
        !transition_playing(&w, p),
        "[0][1] does not loop, but no transition is played"
    );
    words(&mut w, p).set_transition_playing(true);
    apply(&mut w, 0);
    assert!(transition_playing(&w, p), "[1][0] loops, but the byte is left");
    words(&mut w, p).load(2);
    apply(&mut w, 2);
    assert_eq!(interactive_byte(&w, p), 0, "a held state with no action, applied again");
}

/// If a placeable of a type removed when dead has its state applied at once while its health is below 1, then the
/// placeable shall immediately queue its destroy with no delay. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074FA33,
/// 0x0074FAB2, 0x0074FAB9, 0x0074FAC4, 0x0074FAD2]
#[test]
fn a_dead_placeable_of_a_removed_type_applied_at_once_is_destroyed_at_once() {
    struct Case {
        name: &'static str,
        appearance: i32,
        health: i32,
        instant: bool,
        destroyed: bool,
    }
    const fn row(name: &'static str, appearance: i32, health: i32, instant: bool, destroyed: bool) -> Case {
        Case {
            name,
            appearance,
            health,
            instant,
            destroyed,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("dead at 0, removed type", 5, 0, true, true),
        row("dead below 0, removed type", 5, -3, true, true),
        row("alive, removed type", 5, 1, true, false),
        row("dead, kept type", 1, 0, true, false),
        row("dead, removed type, not at once", 5, 0, false, false),
    ];
    for case in cases {
        let mut w = World::default().with_clock(|c| c.now = 7.0);
        let p = standing(&mut w, case.appearance, 0);
        words(&mut w, p).durability.health = case.health;
        for_script_set_placeable_state(&mut functions(&mut w, &FourStates, None).game, p, 1, case.instant);
        assert_eq!(destroy_due(&w, p), case.destroyed.then_some(7.0), "{}", case.name);
    }
}

/// When a conversation releases a placeable it held, the placeable shall immediately apply the state it holds again at
/// once, and nothing of a creature's release. [ReleaseLookAt 0x007F2800: 0x007F2B2E..0x007F2B57; SnapToCurrentState
/// 0x0074FBC0, 0x0074FBC7]
#[test]
fn a_conversations_release_snaps_a_placeable_to_the_state_it_holds() {
    let mut w = World::default().with_clock(|c| c.now = 7.0);
    let p = standing(&mut w, 1, 2);
    let doomed = standing(&mut w, 5, 1);
    words(&mut w, doomed).durability.health = 0;
    let mut f = functions(&mut w, &FourStates, None);
    assert_eq!(scene_objects::release_look_at(&mut f.game, p, None), None);
    assert_eq!(scene_objects::release_look_at(&mut f.game, doomed, None), None);
    assert_eq!(
        (stored(&w, p), interactive_byte(&w, p), transition_playing(&w, p)),
        (2, 0, false)
    );
    assert!(!destroy_pending(&w, p));
    assert_eq!(
        (stored(&w, doomed), labels(&w, doomed).1.as_deref()),
        (1, Some("s20")),
        "the labels made again"
    );
    assert_eq!(destroy_due(&w, doomed), Some(7.0));
    assert!(w.told::<crate::conversation::scene_objects::ReleasePlay>().is_empty());
}

/// When a placeable's model arrives, the placeable shall immediately, in this order: play its stored state's idle,
/// store that state (0 past the rows), set its activity. [OnModelReady 0x00751FB0: 0x00752071, 0x00752076, 0x0075208B,
/// 0x00752096; ForScript_SetPlaceableState 0x0074FA9E, 0x0074FB10; IsActive 0x00699FA0]
#[test]
fn a_models_arrival_applies_the_stored_state_at_once_then_the_activity() {
    struct Case {
        name: &'static str,
        appearance: i32,
        state: i32,
        active: bool,
        deactivating: bool,
        after: Arrived,
    }
    /// What the arrival leaves: the state, its look, the interactive byte, the activity, the activity handed to the
    /// host.
    #[derive(Debug, PartialEq)]
    struct Arrived(i32, Option<Look>, i32, bool, usize);
    const fn row(
        name: &'static str,
        appearance: i32,
        state: i32,
        active: bool,
        deactivating: bool,
        after: Arrived,
    ) -> Case {
        Case {
            name,
            appearance,
            state,
            active,
            deactivating,
            after,
        }
    }
    const IDLE: fn(i32) -> Option<Look> = |state| Some(Look::Idle { state });
    #[rustfmt::skip]
    let cases = [
        row("its state again, its idle", 1, 1, true, false, Arrived(1, IDLE(1), 1, true, 0)),
        row("past the rows: the idle asked of it, 0 stored after", 1, 3, true, false, Arrived(0, IDLE(3), 1, true, 0)),
        row("far past the rows", 1, 7, true, false, Arrived(0, IDLE(7), 1, true, 0)),
        row("a state with no action", 1, 2, true, false, Arrived(2, IDLE(2), 0, true, 0)),
        row("inactive stays inactive", 1, 0, false, false, Arrived(0, IDLE(0), 1, false, 0)),
        row("a state with no action, inactive", 1, 2, false, false, Arrived(2, IDLE(2), 0, false, 0)),
        row("a pending deactivation", 1, 0, true, true, Arrived(0, IDLE(0), 1, false, 1)),
        row("no state table keeps the state", 9, 7, true, false, Arrived(7, None, 1, true, 0)),
        row("no state table, the activity step runs", 9, 7, true, true, Arrived(7, None, 1, false, 1)),
    ];
    for case in cases {
        let mut w = World::default();
        let p = standing(&mut w, case.appearance, case.state);
        w.activity_mut(p).unwrap().active = case.active;
        w.activity_mut(p).unwrap().deactivating = case.deactivating;
        arrive(&mut w, p, false);
        let o = w.activity(p).unwrap();
        let after = Arrived(
            stored(&w, p),
            look(&w, p),
            interactive_byte(&w, p),
            o.active,
            w.visuals().activity().len(),
        );
        assert_eq!(after, case.after, "{}", case.name);
        assert!(
            !w.activity(p).unwrap().deactivating,
            "{}: the pending byte cleared",
            case.name
        );
    }
    // Immediate application (0x0074FA2C) leaves the transition byte alone and refreshes
    // labels with the enabled texts, including the "?" fallback when no StrRef exists.
    for (state, playing) in [(1, false), (0, true)] {
        let mut w = World::default();
        let p = standing(&mut w, 1, state);
        words(&mut w, p).set_transition_playing(playing);
        arrive(&mut w, p, false);
        assert_eq!(transition_playing(&w, p), playing);
        assert_eq!(labels(&w, p), (Some("?Use".into()), Some(String::new())));
    }
}

/// If a placeable's model fails to arrive, then the placeable shall never apply its state. [OnModelReady 0x00751FB0:
/// 0x00751FE2]
#[test]
fn a_failed_model_applies_nothing() {
    let mut w = World::default();
    let p = standing(&mut w, 5, 2);
    words(&mut w, p).durability.health = 0;
    arrive(&mut w, p, true);
    assert_eq!((interactive_byte(&w, p), labels(&w, p).0, look(&w, p)), (1, None, None));
    assert!(!destroy_pending(&w, p));
}

/// If a placeable's model arrives while its health is below 1 and its type is removed when dead, then the placeable
/// shall immediately queue its destroy with no delay. [OnModelReady 0x00751FB0; ForScript_SetPlaceableState 0x0074FAB2,
/// slot 0x198 given 0]
#[test]
fn a_dead_placeable_of_a_removed_type_is_destroyed_as_its_model_arrives() {
    #[rustfmt::skip]
    let cases = [("dead at 0, removed type", 5, 0, Some(12.0)), ("dead below 0", 5, -3, Some(12.0)), ("alive", 5, 5, None), ("dead, kept type", 1, 0, None)];
    for (case, appearance, health, due) in cases {
        let mut w = World::default().with_clock(|c| c.now = 12.0);
        let p = standing(&mut w, appearance, 0);
        words(&mut w, p).durability.health = health;
        arrive(&mut w, p, false);
        assert_eq!(destroy_due(&w, p), due, "{case}");
    }
    let (mut w, p, _) = stage(REMOVED_DOOR, OPENED);
    words(&mut w, p).begin_use(CLOSE);
    words(&mut w, p).load(OPENED);
    assert_eq!(
        (state(&mut w, p), action_in_use(&mut w, p)),
        (Value::Int(OPENED), Value::Int(0)),
        "a load clears the use"
    );
    on_model_ready(&mut doors(&mut w).game, p, false);
    assert_eq!(look(&w, p), Some(Look::Idle { state: OPENED }));
    assert!(usable_now(&w, p) && !destroy_pending(&w, p));
}

/// When a placeable's animation ends, the placeable shall immediately clear its transition byte and, dead and of a type
/// removed when dead, fade and queue its destroy 3000 ms on. [OnAnimEventAnimation- Done 0x0074D200: 0x0074D20A,
/// 0x0074D211, 0x0074D21A, 0x0074D220, 0x0074D22D; DestroyObject 0x00696A60]
#[test]
fn an_animations_end_clears_the_transition_and_removes_a_dead_placeable_3_s_on() {
    const ENDED_AT: f64 = 10.0;
    let due = Some(13.0); // 0x0074D22D schedules removal 3000 ms after animation end.
    #[rustfmt::skip]
    let cases = [("dead at 0, removed type", 5, 0, due), ("dead below 0, removed type", 5, -5, due), ("alive, removed type", 5, 4, None), ("dead, kept type", 6, 0, None), ("alive, kept type", 6, 4, None)];
    for (case, appearance, health, due) in cases {
        let mut w = World::default();
        let p = standing(&mut w, appearance, 0);
        words(&mut w, p).set_transition_playing(true);
        words(&mut w, p).durability.health = health;
        w.clock_mut().now = ENDED_AT;
        super::super::placeable_animation_done(&mut w, &Looping, p);
        assert!(!transition_playing(&w, p), "{case}");
        assert_eq!(destroy_due(&w, p), due, "{case}");
        assert_eq!(
            w.model_state(p).unwrap().scene.fade_target(),
            due.is_none(),
            "{case}: faded"
        );
        if due.is_some() {
            w.clock_mut().now = ENDED_AT + 1.0;
            super::super::placeable_animation_done(&mut w, &Looping, p);
            assert_eq!(destroy_due(&w, p), due, "{case}: the first deadline stands");
        }
    }
    // #296: the Alienage's gate (404, removed when dead) bashed to death goes from its animation's end, not its state's
    // set.
    let gate = removed_when_dead(404);
    let mut w = World::default().with_clock(|c| c.now = ENDED_AT);
    let p = standing(&mut w, 404, 0);
    words(&mut w, p).durability.health = 0;
    set_placeable_state(&mut functions(&mut w, &gate, None).game, p, 1);
    assert!(!destroy_pending(&w, p), "not from the state's set");
    super::super::placeable_animation_done(&mut w, &gate, p);
    assert_eq!(destroy_due(&w, p), due);
}
