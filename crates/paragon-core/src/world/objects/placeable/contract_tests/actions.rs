//! What a user may do to a placeable: the two actions its state offers (`GetAction` 0x0074C720), a use that asks one
//! (`UseObject` 0x007A78F0), the script's answer (`ForScript_SetPlaceableActionResult` 0x0074FC10 over the state
//! table's `GetActionResult` 0x00A3BB10), the labels the pointer shows (`RefreshActionLabels` 0x0074C760) and whether
//! the controlled creature can unlock it (`CanPerformPlaceableAction` 0x006A8860).

use super::*;
use crate::game::carry_out::use_object;
use crate::scripting::commands::names::SET_PLACEABLE_ACTION_RESULT;
use crate::world::objects::placeable::set_placeable_state;
use crate::world::objects::placeable::{StateRow, placeable_action};
use crate::world::objects::placeables::can_perform_placeable_action;
use crate::world::objects::placeables::refresh_action_labels;

/// placeable_interactions' Destroy row, the action `CCPlaceable::GetAction` tests (`CMP AX, 0x4` at 0x0074C744).
const DESTROY_ACTION: i32 = 4;

/// When a placeable's action N is asked, the placeable shall immediately answer its current state row's ActionN, 0 with
/// no state table or no rules, and 0 for a Destroy while it is plot. [CCPlaceable::GetAction 0x0074C720: 0x0074C744,
/// 0x0074C748, 0x0074C751, JZ 0x0074C756; PlaceableStateTable::GetAction 0x00A3BAE0]
#[test]
fn a_placeables_action_is_its_states_row_and_no_destroy_while_plot() {
    struct Case {
        name: &'static str,
        appearance: i32,
        state: i32,
        plot: bool,
        rules: bool,
        actions: [i32; 2],
    }
    const fn row(name: &'static str, appearance: i32, state: i32, plot: bool, rules: bool, actions: [i32; 2]) -> Case {
        Case {
            name,
            appearance,
            state,
            plot,
            rules,
            actions,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("state 0's Action0 and Action1", 1, 0, false, true, [5, 6]),
        row("state 2's: read from the state held", 1, 2, false, true, [DESTROY_ACTION, 7]),
        row("no state table", 9, 0, false, true, [0, 0]),
        row("no rules", 1, 0, false, false, [0, 0]),
        row("a plot placeable's Destroy is none, at either index", 1, 1, true, true, [0, 0]),
        row("a Destroy off a plot placeable", 1, 1, false, true, [DESTROY_ACTION, DESTROY_ACTION]),
        row("a plot placeable's other actions", 1, 0, true, true, [5, 6]),
        row("a plot placeable's row with both: only the Destroy cleared", 1, 2, true, true, [0, 7]),
    ];
    let actions = rows()
        .state(1, 0, [5, 0, 0, 6, 0, 0, 0])
        .state(1, 1, [DESTROY_ACTION, 0, 0, DESTROY_ACTION, 0, 0, 0])
        .state(1, 2, [DESTROY_ACTION, 0, 0, 7, 0, 0, 0]);
    for case in cases {
        let (mut w, p) = made_of(case.appearance);
        words(&mut w, p).load(case.state);
        if case.plot {
            standing_of(&mut w, p).protection.plot = true;
        }
        let data: Option<&dyn Data> = if case.rules { Some(&actions) } else { None };
        assert_eq!(
            [0, 1].map(|n| placeable_action(&w, data.unwrap_or(&crate::game::NO_TABLES), p, n)),
            case.actions,
            "{}",
            case.name
        );
    }
}

/// If a use asks an action the placeable's current state does not offer, then the use shall immediately fail with -1,
/// store nothing and queue no event. [UseObject 0x007A78F0; CCPlaceable::GetAction 0x0074C720]
#[test]
fn a_use_must_name_an_action_the_state_offers() {
    struct Case {
        name: &'static str,
        state: i32,
        plot: bool,
        action: i32,
        taken: bool,
    }
    const fn row(name: &'static str, state: i32, plot: bool, action: i32, taken: bool) -> Case {
        Case {
            name,
            state,
            plot,
            action,
            taken,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("the locked door's Unlock", LOCKED, false, UNLOCK, true),
        row("an Open on a locked door", LOCKED, false, OPEN, false),
        row("the closed door's first action", CLOSED, false, OPEN, true),
        row("the closed door's second action", CLOSED, false, DESTROY, true),
        row("a Destroy on a plot door", CLOSED, true, DESTROY, false),
        row("nothing on a destroyed door", DESTROYED, false, OPEN, false),
    ];
    for case in cases {
        let (mut w, p, user) = stage(DOOR, case.state);
        if case.plot {
            standing_of(&mut w, p).protection.plot = true;
        }
        let answer = use_object(&mut w, &DOORS, p, user, case.action);
        assert_eq!(answer, if case.taken { 1 } else { -1 }, "{}", case.name);
        assert_eq!(
            action_in_use(&mut w, p),
            Value::Int(if case.taken { case.action } else { 0 }),
            "{}",
            case.name
        );
        assert_eq!(
            events(&mut w, EVENT_USE).len(),
            usize::from(case.taken),
            "{}",
            case.name
        );
    }
}

/// When a use is taken, the use shall queue EVENT_TYPE_USE (14) to the placeable for the next drain, the user its
/// creator, int 0 1 when the user stands on the side the placeable faces and 0 otherwise. [UseObject 0x007A78F0]
#[test]
fn a_use_tells_the_script_who_used_it_and_from_which_side() {
    for (user_at, front) in [(Vec3::Y, 1), (Vec3::X, 1), (Vec3::new(0.0, -1.0, 0.0), 0)] {
        let (mut w, p, user) = stage(DOOR, CLOSED);
        w.place_mut(p).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        w.place_mut(user).unwrap().position = user_at;
        use_object(&mut w, &DOORS, p, user, OPEN);
        assert_eq!(w.queue_len(), 1);
        let used = w.take_last_queued(p, EVENT_USE).expect("USE queued to the placeable");
        assert_eq!((used.at, used.event.creator), (w.world_ms(), user));
        assert_eq!(used.event.data.ints(), [front], "user at {user_at:?}");
    }
    // GetPlaceableAction answers the action the use stored.
    let (mut w, door) = made_of(1);
    let area = w.place(door).unwrap().area;
    let user = w.add(ObjectType::Creature, "u", "u", area, Vec3::new(1.0, 0.0, 0.0));
    use_object(&mut w, &door_rows(), door, user, 1);
    assert_eq!(action_asked(&mut w, door), [Value::Int(1)]);
}

/// When a script runs GetPlaceableAction(o), the script command shall immediately push one int, the placeable's action
/// in use, 0 for none or for anything not a placeable. [GETPLACEABLEACTION 0x0065EF60: 0x0065EF6F, 0x0065EF94,
/// 0x0065EF96, 0x0065EFA4]
#[test]
fn get_placeable_action_answers_the_action_in_use_of_a_placeable_alone() {
    let (mut w, p) = made_of(1);
    assert_eq!(action_asked(&mut w, p), [Value::Int(0)], "none set");
    words(&mut w, p).begin_use(5);
    assert_eq!(action_asked(&mut w, p), [Value::Int(5)]);
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let module = w.module();
    for o in [c, area, module, OBJECT_INVALID] {
        assert_eq!(action_asked(&mut w, o), [Value::Int(0)], "object {o}");
    }
}

/// When a row's result for an action is asked, the state table shall immediately answer the SuccessN (SuccessNa with
/// the variation) of the first ActionN, 0 then 1, matching it in 16 bits. [PlaceableStateTable::GetActionResult
/// 0x00A3BB10: 0x00A3BB27, 0x00A3BB40, 0x00A3BB52, 0x00A3BB63, 0x00A3BB70; CCPlaceable 0x0074FC40]
#[test]
fn a_rows_result_is_its_first_matching_actions_success() {
    /// A row: Action0 1 (Success0 2, Success0a 4), Action1 5 (Success1 6, Success1a 7).
    const ROW: [i32; 7] = [1, 2, 4, 5, 6, 7, 0];
    struct Case {
        name: &'static str,
        row: [i32; 7],
        action: i32,
        variation: bool,
        result: Option<i32>,
    }
    const fn row(name: &'static str, row: [i32; 7], action: i32, variation: bool, result: Option<i32>) -> Case {
        Case {
            name,
            row,
            action,
            variation,
            result,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("Action0's Success0", ROW, 1, false, Some(2)),
        row("Action0's Success0a", ROW, 1, true, Some(4)),
        row("Action1's Success1", ROW, 5, false, Some(6)),
        row("Action1's Success1a", ROW, 5, true, Some(7)),
        row("an action in neither", ROW, 3, false, None),
        row("an action in neither, the variation", ROW, 3, true, None),
        row("an action of 0 matches none", [0, 2, 4, 0, 6, 7, 0], 0, false, None),
        row("an action of 0 with the variation", [0, 2, 4, 0, 6, 7, 0], 0, true, None),
        row("both entries: Action0 first", [1, 2, 4, 1, 6, 7, 0], 1, false, Some(2)),
        row("both entries: Action0's variation", [1, 2, 4, 1, 6, 7, 0], 1, true, Some(4)),
        row("-1 never matches", [-1, 2, 4, 0, 0, 0, 0], -1, false, None),
        row("an action past 0xFFFF matches nothing", ROW, 0x1_0001, false, None),
        row("the row's -1 is 0xFFFF", [-1, 2, 4, 0, 0, 0, 0], 0xFFFF, false, Some(2)),
        row("a result of -1 is none", [1, -1, -1, 0, 0, 0, 0], 1, false, None),
        row("a variation's result of -1 is none", [1, -1, -1, 0, 0, 0, 0], 1, true, None),
        row("a result of 0xFFFF is none", [1, 0xFFFF, 0, 0, 0, 0, 0], 1, false, None),
        row("the result's 16 bits", [1, 0x1_0002, 0, 0, 0, 0, 0], 1, false, Some(2)),
    ];
    for case in cases {
        assert_eq!(
            StateRow::from_cells(case.row).result_of(case.action, case.variation),
            case.result,
            "{}",
            case.name
        );
    }
}

/// When a script runs SetPlaceableActionResult(o, A, success, variation), the placeable shall immediately change to its
/// current row's result for A on success and else keep its state. [SETPLACEABLEACTIONRESULT 0x0065EEC0;
/// ForScript_SetPlaceableActionResult 0x0074FC10: 0x0074FC1E, 0x0074FC20, 0x0074FC2F, 0x0074FC40]
#[test]
fn the_scripts_answer_to_a_use_moves_the_state_by_the_row() {
    struct Case {
        name: &'static str,
        appearance: i32,
        state: i32,
        action: i32,
        success: i32,
        variation: i32,
        after: i32,
    }
    const fn row(
        name: &'static str,
        appearance: i32,
        state: i32,
        action: i32,
        success: i32,
        variation: i32,
        after: i32,
    ) -> Case {
        Case {
            name,
            appearance,
            state,
            action,
            success,
            variation,
            after,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("Action0 gives Success0", 1, 0, 1, 1, 0, 2),
        row("any non-zero success and variation give Success0a", 1, 0, 1, 7, 2, 4),
        row("Action1 gives Success1", 1, 0, 5, 1, 0, 6),
        row("Action1 with the variation gives Success1a", 1, 0, 5, 1, 1, 7),
        row("a failure", 1, 0, 1, 0, 0, 0),
        row("a failure with the variation", 1, 0, 1, 0, 1, 0),
        row("an action of 0", 1, 0, 0, 1, 0, 0),
        row("an action the row offers in neither", 1, 0, 3, 1, 1, 0),
        row("Action0's result of -1 is taken before Action1's", 1, 1, 1, 1, 0, 1),
        row("a result of -1 with the variation", 1, 1, 1, 1, 1, 1),
        row("the current state's row: state 1 has not action 5", 1, 1, 5, 1, 0, 1),
        row("no state table", 2, 0, 1, 1, 0, 0),
    ];
    let results = rows()
        .state(1, 0, [1, 2, 4, 5, 6, 7, 0])
        .state(1, 1, [1, -1, -1, 1, 3, 3, 0])
        .state(1, crate::test_support::ANY, [9, 0, 0, 0, 0, 0, 0]);
    for case in cases {
        let (mut w, p) = made_of(case.appearance);
        words(&mut w, p).load(case.state);
        words(&mut w, p).begin_use(1);
        let args = [
            Value::Object(p),
            Value::Int(case.action),
            Value::Int(case.success),
            Value::Int(case.variation),
        ];
        assert_eq!(
            call_with(
                &mut w,
                Some(&results),
                OBJECT_INVALID,
                SET_PLACEABLE_ACTION_RESULT,
                &args
            ),
            [],
            "{}",
            case.name
        );
        assert_eq!(stored(&w, p), case.after, "{}", case.name);
        let moved = case.after != case.state;
        assert_eq!(
            look(&w, p).is_some(),
            moved,
            "{}: a transition asked only by a change",
            case.name
        );
    }
    // GetActionResult (0x00A3BB10) cannot move a state outside the controller.
    let two = rows()
        .count(1, 2)
        .state(1, 0, [1, 1, 0, 0, 0, 0, 0])
        .state(1, 1, [1, 0, 0, 0, 0, 0, 0]);
    for (initial, after) in [(0, 1), (1, 0), (2, 2), (0xffff, 0xffff)] {
        let (mut w, p) = made_of(1);
        words(&mut w, p).load(initial);
        let args = [Value::Object(p), Value::Int(1), Value::Int(1), Value::Int(0)];
        call_with(&mut w, Some(&two), OBJECT_INVALID, SET_PLACEABLE_ACTION_RESULT, &args);
        assert_eq!(stored(&w, p), after, "initial state {initial}");
    }

    // The door install.
    #[rustfmt::skip]
    let doors_cases = [("an unlock that succeeds", LOCKED, UNLOCK, true, false, CLOSED), ("an unlock that fails", LOCKED, UNLOCK, false, false, LOCKED), ("an open", CLOSED, OPEN, true, false, OPENED), ("an open with the variation", CLOSED, OPEN, true, true, OPENED_AWAY), ("an action the row has not", OPENED, OPEN, true, false, OPENED), ("the action of none", OPENED, 0, true, false, OPENED)];
    for (case, s, action, success, variation, after) in doors_cases {
        let (mut w, p, user) = stage(DOOR, s);
        if action == UNLOCK {
            assert_eq!(placeable_action(&w, &DOORS, p, 0), UNLOCK);
            assert_eq!(use_object(&mut w, &DOORS, p, user, UNLOCK), 1);
        } else {
            words(&mut w, p).begin_use(action);
        }
        action_result(&mut w, p, action, success, variation);
        assert_eq!(state(&mut w, p), Value::Int(after), "{case}");
        if action == UNLOCK {
            assert_eq!(placeable_action(&w, &DOORS, p, 0), if success { OPEN } else { UNLOCK });
            assert!(crate::world::objects::door::door_blocks(&w, &DOORS, p));
        }
    }
}

/// When a script runs SetPlaceableActionResult, the placeable shall immediately clear its action in use, whatever the
/// result, and anything not a placeable shall be left alone. [ForScript_SetPlaceableActionResult 0x0074FC10:
/// 0x0074FC4F; SETPLACEABLEACTIONRESULT 0x0065EEC0: 0x0065EF2E]
#[test]
fn the_scripts_answer_clears_the_action_in_use_either_way() {
    #[rustfmt::skip]
    let cases = [("a success", 1, 1, 1), ("a failure", 1, 0, 1), ("an action not offered", 8, 1, 1), ("no state table", 1, 1, 2)];
    for (case, action, success, appearance) in cases {
        let (mut w, p) = made_of(appearance);
        words(&mut w, p).begin_use(1);
        let args = [Value::Object(p), Value::Int(action), Value::Int(success), Value::Int(0)];
        call_with(
            &mut w,
            Some(&door_rows()),
            OBJECT_INVALID,
            SET_PLACEABLE_ACTION_RESULT,
            &args,
        );
        assert_eq!(in_use(&w, p), 0, "{case}");
        assert_eq!(action_asked(&mut w, p), [Value::Int(0)], "{case}");
    }
    let (mut w, p) = made_of(1);
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = 1;
    for o in [c, area, OBJECT_INVALID] {
        let args = [Value::Object(o), Value::Int(1), Value::Int(1), Value::Int(0)];
        assert_eq!(
            call_with(
                &mut w,
                Some(&door_rows()),
                OBJECT_INVALID,
                SET_PLACEABLE_ACTION_RESULT,
                &args
            ),
            [],
            "object {o}"
        );
    }
    assert!(w.placeable(c).is_none() && w.placeable(area).is_none());
}

/// When statecnt_door's door is used and answered, the placeable shall immediately go by its rows: Open_2 by the
/// variation, back by Close, and Dead with no action and not interactive. [ForScript_SetPlaceableActionResult
/// 0x0074FC10; ForScript_SetPlaceableState 0x0074F9D0: 0x0074FB8E..0x0074FBA1]
#[test]
fn a_door_opens_and_closes_by_its_state_table() {
    let data = door_rows();
    let (mut w, door) = made_of(1);
    let answer = |w: &mut World, action: i32, success: i32, variation: i32| {
        let args = [
            Value::Object(door),
            Value::Int(action),
            Value::Int(success),
            Value::Int(variation),
        ];
        call_with(w, Some(&data), OBJECT_INVALID, SET_PLACEABLE_ACTION_RESULT, &args);
        stored(w, door)
    };
    words(&mut w, door).begin_use(1);
    assert_eq!(answer(&mut w, 1, 1, 1), 4, "OPEN with the variation: the other way");
    assert_eq!(look(&w, door), Some(Look::Transition { from: 0, to: 4 }));
    assert_eq!(in_use(&w, door), 0);
    #[rustfmt::skip]
    let steps = [("CLOSE from Open_2", 2, 1, 0), ("a failed OPEN", 1, 0, 0), ("an action not offered", 3, 1, 0), ("OPEN", 1, 1, 2)];
    for (step, action, success, after) in steps {
        assert_eq!(answer(&mut w, action, success, 0), after, "{step}");
    }
    assert!(w.activity(door).unwrap().active);
    set_placeable_state(&mut functions(&mut w, &data, None).game, door, 3);
    assert!(w.activity(door).unwrap().active, "still drawn");
    assert_eq!(interactive_byte(&w, door), 0);
}

/// When a placeable's labels are made, the placeable shall immediately label GetAction(0) and GetAction(1) by their
/// StrRef's text, else "?" and the Label, empty for no action. [RefreshActionLabels 0x0074C760: 0x0074C79F, 0x0074C7E3,
/// 0x0074C7FC, 0x0074C84E, 0x0074C8A2, 0x0074C8D0]
#[test]
fn the_labels_are_the_actions_texts_or_a_question_mark_and_the_label() {
    struct Case {
        name: &'static str,
        offers: [i32; 2],
        enabled: bool,
        plot: bool,
        labels: [&'static str; 2],
    }
    const fn row(name: &'static str, offers: [i32; 2], enabled: bool, plot: bool, labels: [&'static str; 2]) -> Case {
        Case {
            name,
            offers,
            enabled,
            plot,
            labels,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("Action0 alone: the second empty", [1, 0], true, false, ["s11", ""]),
        row("Action1 alone: the first empty", [0, 1], true, false, ["", "s11"]),
        row("a StrRef gives its text", [1, 1], true, false, ["s11", "s11"]),
        row("a StrRef of 0 gives ? and the Label; no cells ? alone", [2, 3], true, false, ["?Label2", "?"]),
        row("disabled: the first reads DisabledStrRef", [1, 0], false, false, ["s12", ""]),
        row("disabled: the first reads DisabledLabel", [2, 0], false, false, ["?DisabledLabel2", ""]),
        row("disabled: the second reads StrRef", [0, 1], false, false, ["", "s11"]),
        row("disabled: the second reads Label", [0, 2], false, false, ["", "?Label2"]),
        row("a Destroy off a plot placeable", [4, 0], true, false, ["s44", ""]),
        row("a plot placeable's Destroy is no action", [4, 0], true, true, ["", ""]),
    ];
    for case in cases {
        let (mut w, p) = made_of(case.offers[0] * 10 + case.offers[1]);
        w.placeable_mut(p).unwrap().labels.primary_action.text = Some("old".into());
        if case.plot {
            standing_of(&mut w, p).protection.plot = true;
        }
        refresh_action_labels(&mut functions(&mut w, &Interactions, None).game, p, case.enabled);
        let [first, second] = case.labels;
        assert_eq!(
            labels(&w, p),
            (Some(first.into()), Some(second.into())),
            "{}",
            case.name
        );
    }
    let (mut w, p) = made_of(11);
    w.placeable_mut(p).unwrap().labels.primary_action.text = Some("old".into());
    refresh_action_labels(&mut no_rules(&mut w).game, p, true);
    assert_eq!(labels(&w, p), (Some("old".into()), None), "no rules: nothing written");
}

/// When a placeable is loaded, the placeable shall make its labels after its template, its instance's or save's fields
/// and its saved state, in this order, so a plot byte laid on last decides them. [LoadFromAreaInstance 0x0074EFE0:
/// 0x0074F0BE, 0x0074F0FA, 0x0074F193, 0x0074F1A3, 0x0074F1D2; FinishLoad 0x0075298B]
#[test]
fn a_loaded_placeables_labels_follow_its_own_fields() {
    // The template's: Destroy offered, not plot.
    let (mut w, plot) = made_of(40);
    let area = w.place(plot).unwrap().area;
    let plain = made_in(&mut w, area);
    w.model_state_mut(plain).unwrap().appearance = 40;
    let refresh = |w: &mut World, p: u32| {
        refresh_action_labels(&mut functions(w, &Interactions, None).game, p, true);
        labels(w, p).0.unwrap()
    };
    // A refresh before the save's state labels the template's Destroy, and nothing changes it until the refresh runs
    // again.
    assert_eq!(refresh(&mut w, plot), "s44");
    standing_of(&mut w, plot).protection.plot = true;
    assert_eq!(labels(&w, plot).0.as_deref(), Some("s44"));
    assert_eq!(refresh(&mut w, plot), "", "the save's plot, then FinishLoad");
    // An instance's fields: plot on one, the template's on the other.
    standing_of(&mut w, plot).protection.plot = false;
    let instance = |plot| crate::world::area::InstanceReactions {
        plot,
        ..Default::default()
    };
    w.read_instance_reactions(plot, &instance(Some(true)));
    w.read_instance_reactions(plain, &instance(None));
    assert_eq!(
        (refresh(&mut w, plot), refresh(&mut w, plain)),
        (String::new(), "s44".to_owned())
    );
}

/// The rogue's talent HIDDEN_ROGUE (`CanPerformPlaceableAction` 0x006A8860's ability id).
const HIDDEN_ROGUE: i32 = 0xFB4;
/// The pick-lock level from which HIDDEN_ROGUE picks no lock (`JGE` at 0x006A8894).
const PICK_LOCK_LIMIT: i32 = 10_000;

/// When the pointer asks whether the controlled creature can do a placeable's primary action, the creature shall
/// immediately answer yes but for an Unlock it can neither pick nor open by key. [CanPerformPlaceableAction 0x006A8860:
/// 0x006A8877, 0x006A8888, 0x006A8894, 0x006A88AA, 0x006A88B9, 0x006A88CD, 0x006A88D4]
#[test]
fn an_unlock_is_enabled_by_the_rogue_on_a_light_lock_or_by_the_key() {
    struct Case {
        name: &'static str,
        action: i32,
        key_required: i32,
        lock: i32,
        key_tag: Option<&'static str>,
        rogue: bool,
        items: &'static [&'static str],
        enabled: bool,
    }
    #[rustfmt::skip]
    const fn row(name: &'static str, action: i32, key_required: i32, lock: i32, key_tag: Option<&'static str>, rogue: bool, items: &'static [&'static str], enabled: bool) -> Case {
        Case { name, action, key_required, lock, key_tag, rogue, items, enabled }
    }
    #[rustfmt::skip]
    let cases = [
        row("Open, locked or not", OPEN, 1, 0, Some("key"), false, &[], true),
        row("action 0", 0, 1, 0, Some("key"), false, &[], true),
        row("Close", CLOSE, 1, 0, Some("key"), false, &[], true),
        row("Destroy", DESTROY, 1, 0, Some("key"), false, &[], true),
        row("Unlock, no key and no rogue", UNLOCK, 1, 0, Some("key"), false, &[], false),
        row("Unlock, a light lock, no rogue", UNLOCK, 0, PICK_LOCK_LIMIT - 1, Some("key"), false, &[], false),
        row("Unlock, a light lock, the rogue", UNLOCK, 0, PICK_LOCK_LIMIT - 1, Some("key"), true, &[], true),
        row("Unlock, a heavy lock, the rogue", UNLOCK, 0, PICK_LOCK_LIMIT, Some("key"), true, &[], false),
        row("Unlock, a heavy lock, the key", UNLOCK, 0, PICK_LOCK_LIMIT, Some("key"), true, &["key"], true),
        row("Unlock, a required key, the rogue", UNLOCK, 1, 1, Some("key"), true, &[], false),
        row("Unlock, another tag", UNLOCK, 1, 0, Some("key"), false, &["other"], false),
        row("Unlock, the key among others", UNLOCK, 1, 0, Some("key"), false, &["other", "key"], true),
        row("Unlock, the tag in another case", UNLOCK, 1, 0, Some("key"), false, &["KEY"], false),
        row("Unlock, rogue with wrong-case key", UNLOCK, 1, 10, Some("KeepKey"), true, &["keepkey"], false),
        row("Unlock, rogue with matching key", UNLOCK, 1, 10, Some("KeepKey"), true, &["keepkey", "KeepKey"], true),
        row("Unlock, no key tag, an item tagged", UNLOCK, 1, 0, None, false, &["key"], false),
        row("Unlock, no key tag, an item of an empty tag", UNLOCK, 1, 0, None, false, &["key", ""], true),
    ];
    for case in cases {
        let mut w = World::default();
        let creature = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
        words(&mut w, chest).lock.key_required = case.key_required;
        words(&mut w, chest).lock.pick_lock = case.lock;
        if let Some(tag) = case.key_tag {
            w.placeable_mut(chest).unwrap().lock.key.name = tag.into();
        }
        if case.rogue {
            w.abilities_mut(creature)
                .unwrap()
                .give(crate::game::abilities::held::AbilityType::Talent, HIDDEN_ROGUE);
        }
        for tag in case.items {
            tagged_item(&mut w, creature, tag);
        }
        assert_eq!(
            can_perform_placeable_action(&mut w, &crate::game::NO_TABLES, creature, chest, case.action),
            case.enabled,
            "{}",
            case.name
        );
    }
}

/// When the pointer has asked whether an Unlock can be done, the placeable shall immediately make its labels with that
/// answer: the disabled texts while it cannot. [CanPerformPlaceableAction 0x006A8860: 0x006A88E2, 0x006A88E9;
/// RefreshActionLabels 0x0074C760]
#[test]
fn the_unlocks_answer_makes_the_labels_disabled_or_enabled() {
    let mut w = World::default();
    let creature = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    words(&mut w, chest).lock.key_required = 1;
    w.placeable_mut(chest).unwrap().lock.key.name = "key".into();
    assert!(!can_perform_placeable_action(
        &mut w,
        &UnlockLabels,
        creature,
        chest,
        UNLOCK
    ));
    assert_eq!(labels(&w, chest).0.as_deref(), Some("?DisabledLabel"));
    tagged_item(&mut w, creature, "key");
    assert!(can_perform_placeable_action(
        &mut w,
        &UnlockLabels,
        creature,
        chest,
        UNLOCK
    ));
    assert_eq!(labels(&w, chest).0.as_deref(), Some("?Label"));
}
