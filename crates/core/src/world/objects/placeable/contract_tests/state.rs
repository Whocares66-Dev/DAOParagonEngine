//! A placeable's state change (`ForScript_SetPlaceableState` 0x0074F9D0) as a script's SetPlaceableState, a use's answer,
//! a model's arrival, a conversation's release and a load make it: what is stored, the transition asked of the model,
//! the transition byte, the interactive byte, the labels, and the dead placeable removed.

use super::*;
use crate::conversation::scene_objects;
use crate::scripting::commands::names::SET_PLACEABLE_STATE;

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
    assert_eq!(
        [c, area, module].map(|o| stored(&w, o)),
        [0; 3],
        "nothing but a placeable holds a state"
    );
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
        functions(&mut w, &FourStates, None).for_script_set_placeable_state(p, case.to, case.instant);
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
    let set = |w: &mut World, s: i32| functions(w, &FourStates, None).for_script_set_placeable_state(p, s, false);
    set(&mut w, 1);
    assert_eq!(look(&w, p), Some(Look::Transition { from: 0, to: 1 }));
    set(&mut w, 3);
    assert_eq!(look(&w, p), Some(Look::Transition { from: 1, to: 3 }));
}

/// When SetPlaceableState is given a state, the placeable shall take its low 16 bits as the state: one that differs from
/// the held state only above them names the held state and changes nothing. [ForScript_SetPlaceableState 0x0074F9D0:
/// `CMP AX, BP` at 0x0074F9ED]
#[test]
fn a_state_is_asked_by_its_low_sixteen_bits() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 2);
    functions(&mut w, &FourStates, None).for_script_set_placeable_state(p, 0x1_0002, false);
    assert_eq!(look(&w, p), None);
    assert_eq!(state(&mut w, p), Value::Int(2));
}

/// If SetPlaceableState names the state the placeable holds, then the placeable shall never change anything: no
/// transition, no labels, no interactive byte. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074F9F0, 0x0074F9F7;
/// SETPLACEABLESTATE 0x0065EEAC]
#[test]
fn the_same_state_set_by_a_script_changes_nothing() {
    for held in [0, 2] {
        let mut w = World::default();
        let p = standing(&mut w, 1, held);
        functions(&mut w, &FourStates, None).for_script_set_placeable_state(p, held, false);
        assert_eq!(
            (look(&w, p), labels(&w, p), interactive_byte(&w, p)),
            (None, (None, None), Some(1)),
            "state {held}"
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
    struct Case {
        name: &'static str,
        from: i32,
        to: i32,
        before: bool,
        after: bool,
    }
    const fn row(name: &'static str, from: i32, to: i32, before: bool, after: bool) -> Case {
        Case {
            name,
            from,
            to,
            before,
            after,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("a tree node that does not loop sets it", 0, 1, false, true),
        row("no tree: the table's Type bit 0 loops and clears it", 1, 2, true, false),
        row("a tree with no node: Type bit 0 loops and clears it", 2, 0, true, false),
        row("a row with no AnimName never loops, its node aside", 2, 1, false, true),
        row("no transition leaves it set", 1, 0, true, true),
        row("no transition leaves it clear", 1, 0, false, false),
    ];
    for case in cases {
        let mut w = World::default();
        let p = standing(&mut w, 1, case.from);
        words(&mut w, p).set_transition_playing(case.before);
        call_with(
            &mut w,
            Some(&Looping),
            OBJECT_INVALID,
            SET_PLACEABLE_STATE,
            &[Value::Object(p), Value::Int(case.to)],
        );
        assert_eq!(transition_playing(&w, p), case.after, "{}", case.name);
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
    super::super::placeable_animation_done(&mut w, Some(&DOORS), p);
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
    let set = |w: &mut World, s: i32| functions(w, &FourStates, None).for_script_set_placeable_state(p, s, false);
    set(&mut w, 1);
    assert_eq!(interactive_byte(&w, p), Some(1), "Action1 alone");
    set(&mut w, 2);
    assert_eq!(interactive_byte(&w, p), Some(0), "no action");
    assert!(!usable_now(&w, p));
    set(&mut w, 0);
    assert_eq!(
        interactive_byte(&w, p),
        Some(0),
        "Action0 does not make it interactive again"
    );
    // The raw row is read, not GetAction's plot rule: a plot placeable offering only Destroy stays interactive.
    let mut w = World::default();
    let plot = standing(&mut w, 1, 0);
    standing_of(&mut w, plot).protection.plot = true;
    functions(&mut w, &FourStates, None).for_script_set_placeable_state(plot, 3, false);
    assert_eq!(super::super::placeable_action(&w, Some(&FourStates), plot, 0), 0);
    assert_eq!(interactive_byte(&w, plot), Some(1));
    // The door install: a destroyed door offers nothing; a later state with actions does not give it back; an item added
    // does (`OnItemAdded` 0x0074BE00).
    let (mut w, p, _) = stage(CHEST, CLOSED);
    set_state(&mut w, p, DESTROYED);
    assert!(!interactive(&w, p));
    set_state(&mut w, p, CLOSED);
    assert!(!interactive(&w, p), "a later state with actions");
    doors(&mut w).placeable_on_item_added(p);
    assert!(interactive(&w, p));
}

/// When a placeable's state changes to one that offers no action, the placeable shall immediately end its interactive
/// marker. [ForScript_SetPlaceableState 0x0074F9D0: CALL at 0x0074FBA1; CCObject::SetObjectInteractive 0x0069BA70]
#[test]
fn a_state_with_no_action_ends_the_interactive_marker() {
    let (mut w, p, _) = stage(CHEST, CLOSED);
    stale_marker(&mut w, p);
    set_state(&mut w, p, DESTROYED);
    assert_eq!(markers(&w, p), 0);
}

/// When a placeable's state changes, the placeable shall immediately make its two action labels again from the new
/// state's actions, the enabled texts. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074FBAA; RefreshActionLabels
/// 0x0074C760]
#[test]
fn a_state_change_makes_the_labels_again_with_the_enabled_texts() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let set = |w: &mut World, s: i32| functions(w, &FourStates, None).for_script_set_placeable_state(p, s, false);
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
    functions(&mut w, &data, None).set_placeable_state(door, 1);
    assert_eq!(labels(&w, door), (Some("Unlock".into()), Some(String::new())));
    functions(&mut w, &data, None).set_placeable_state(door, 0);
    assert_eq!(labels(&w, door), (Some("?Open".into()), Some(String::new())));
}

/// When a placeable's state is applied at once, the placeable shall immediately play the state's idle with no
/// transition, apply a state it already holds again and leave its transition byte. [ForScript_SetPlaceableState
/// 0x0074F9D0: 0x0074F9F2, 0x0074FA2C, 0x0074FA8D, 0x0074FA9E]
#[test]
fn a_state_applied_at_once_plays_its_idle_and_applies_the_same_state_again() {
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    let apply = |w: &mut World, s: i32| functions(w, &FourStates, None).for_script_set_placeable_state(p, s, true);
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
    assert_eq!(
        interactive_byte(&w, p),
        Some(0),
        "a held state with no action, applied again"
    );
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
        if let Some(h) = object(&mut w, p).placeable.as_mut() {
            h.durability.health = case.health;
        }
        functions(&mut w, &FourStates, None).for_script_set_placeable_state(p, 1, case.instant);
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
    if let Some(h) = object(&mut w, doomed).placeable.as_mut() {
        h.durability.health = 0;
    }
    let mut f = functions(&mut w, &FourStates, None);
    assert_eq!(scene_objects::release_look_at(&mut f.game, p, None), None);
    assert_eq!(scene_objects::release_look_at(&mut f.game, doomed, None), None);
    assert_eq!(
        (stored(&w, p), interactive_byte(&w, p), transition_playing(&w, p)),
        (2, Some(0), false)
    );
    assert!(!destroy_pending(&w, p));
    assert_eq!(
        (stored(&w, doomed), labels(&w, doomed).1.as_deref()),
        (1, Some("s20")),
        "the labels made again"
    );
    assert_eq!(destroy_due(&w, doomed), Some(7.0));
    assert!(w.release_shown.is_empty());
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
    /// What the arrival leaves: the state, its look, the interactive byte, the activity, the activity handed to the host.
    #[derive(Debug, PartialEq)]
    struct Arrived(i32, Option<Look>, Option<i32>, bool, usize);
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
        row("its state again, its idle", 1, 1, true, false, Arrived(1, IDLE(1), Some(1), true, 0)),
        row("past the rows: the idle asked of it, 0 stored after", 1, 3, true, false, Arrived(0, IDLE(3), Some(1), true, 0)),
        row("far past the rows", 1, 7, true, false, Arrived(0, IDLE(7), Some(1), true, 0)),
        row("a state with no action", 1, 2, true, false, Arrived(2, IDLE(2), Some(0), true, 0)),
        row("inactive stays inactive", 1, 0, false, false, Arrived(0, IDLE(0), Some(1), false, 0)),
        row("a state with no action, inactive", 1, 2, false, false, Arrived(2, IDLE(2), Some(0), false, 0)),
        row("a pending deactivation", 1, 0, true, true, Arrived(0, IDLE(0), Some(1), false, 1)),
        row("no state table keeps the state", 9, 7, true, false, Arrived(7, None, Some(1), true, 0)),
        row("no state table, the activity step runs", 9, 7, true, true, Arrived(7, None, Some(1), false, 1)),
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
            w.pictures.activity.len(),
        );
        assert_eq!(after, case.after, "{}", case.name);
        assert!(
            !w.activity(p).unwrap().deactivating,
            "{}: the pending byte cleared",
            case.name
        );
    }
    // The labels are the enabled ones, "?" and the Label where the row has no StrRef.
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    arrive(&mut w, p, false);
    assert_eq!(labels(&w, p), (Some("?Use".into()), Some(String::new())));
}

/// When a placeable's model arrives, the placeable shall immediately leave its transition byte as it was.
/// [OnModelReady 0x00751FB0; ForScript_SetPlaceableState 0x0074FA2C]
#[test]
fn a_models_arrival_leaves_the_transition_byte() {
    for held in [false, true] {
        let mut w = World::default();
        let p = standing(&mut w, 1, if held { 0 } else { 1 });
        words(&mut w, p).set_transition_playing(held);
        arrive(&mut w, p, false);
        assert_eq!(transition_playing(&w, p), held);
    }
}

/// If a placeable's model fails to arrive, then the placeable shall never apply its state. [OnModelReady 0x00751FB0:
/// 0x00751FE2]
#[test]
fn a_failed_model_applies_nothing() {
    let mut w = World::default();
    let p = standing(&mut w, 5, 2);
    if let Some(h) = object(&mut w, p).placeable.as_mut() {
        h.durability.health = 0;
    }
    arrive(&mut w, p, true);
    assert_eq!(
        (interactive_byte(&w, p), labels(&w, p).0, look(&w, p)),
        (Some(1), None, None)
    );
    assert!(!destroy_pending(&w, p));
}

/// If a placeable's model arrives while its health is below 1 and its type is removed when dead, then the placeable shall
/// immediately queue its destroy with no delay. [OnModelReady 0x00751FB0; ForScript_SetPlaceableState 0x0074FAB2, slot
/// 0x198 given 0]
#[test]
fn a_dead_placeable_of_a_removed_type_is_destroyed_as_its_model_arrives() {
    #[rustfmt::skip]
    let cases = [("dead at 0, removed type", 5, 0, Some(12.0)), ("dead below 0", 5, -3, Some(12.0)), ("alive", 5, 5, None), ("dead, kept type", 1, 0, None)];
    for (case, appearance, health, due) in cases {
        let mut w = World::default().with_clock(|c| c.now = 12.0);
        let p = standing(&mut w, appearance, 0);
        if let Some(h) = object(&mut w, p).placeable.as_mut() {
            h.durability.health = health;
        }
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
    doors(&mut w).on_model_ready(p, false);
    assert_eq!(look(&w, p), Some(Look::Idle { state: OPENED }));
    assert!(usable_now(&w, p) && !destroy_pending(&w, p));
}

/// When a placeable's animation ends, the placeable shall immediately clear its transition byte and, dead and of a type
/// removed when dead, fade and queue its destroy 3000 ms on. [OnAnimEventAnimation- Done 0x0074D200: 0x0074D20A,
/// 0x0074D211, 0x0074D21A, 0x0074D220, 0x0074D22D; DestroyObject 0x00696A60]
#[test]
fn an_animations_end_clears_the_transition_and_removes_a_dead_placeable_3_s_on() {
    /// The world time (seconds) the animation ends at, and the destroy's delay the end asks for (0x0074D200).
    const ENDED_AT: f64 = 10.0;
    const REMOVAL_DELAY_MS: f64 = 3000.0;
    let due = Some(ENDED_AT + REMOVAL_DELAY_MS / f64::from(crate::ai::ai_slice::MS_PER_SECOND));
    #[rustfmt::skip]
    let cases = [("dead at 0, removed type", 5, 0, due), ("dead below 0, removed type", 5, -5, due), ("alive, removed type", 5, 4, None), ("dead, kept type", 6, 0, None), ("alive, kept type", 6, 4, None)];
    for (case, appearance, health, due) in cases {
        let mut w = World::default();
        let p = standing(&mut w, appearance, 0);
        words(&mut w, p).set_transition_playing(true);
        if let Some(h) = object(&mut w, p).placeable.as_mut() {
            h.durability.health = health;
        }
        w.clock_mut().now = ENDED_AT;
        super::super::placeable_animation_done(&mut w, Some(&Looping), p);
        assert!(!transition_playing(&w, p), "{case}");
        assert_eq!(destroy_due(&w, p), due, "{case}");
        assert_eq!(w.model_state(p).unwrap().scene.shown(), due.is_none(), "{case}: faded");
        if due.is_some() {
            w.clock_mut().now = ENDED_AT + 1.0;
            super::super::placeable_animation_done(&mut w, Some(&Looping), p);
            assert_eq!(destroy_due(&w, p), due, "{case}: the first deadline stands");
        }
    }
    // #296: the Alienage's gate (404, removed when dead) bashed to death goes from its animation's end, not its state's set.
    let gate = removed_when_dead(404);
    let mut w = World::default().with_clock(|c| c.now = ENDED_AT);
    let p = standing(&mut w, 404, 0);
    if let Some(h) = object(&mut w, p).placeable.as_mut() {
        h.durability.health = 0;
    }
    functions(&mut w, &gate, None).set_placeable_state(p, 1);
    assert!(!destroy_pending(&w, p), "not from the state's set");
    super::super::placeable_animation_done(&mut w, Some(&gate), p);
    assert_eq!(destroy_due(&w, p), due);
}
