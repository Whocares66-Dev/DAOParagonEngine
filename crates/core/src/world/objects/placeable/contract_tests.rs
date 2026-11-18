//! The placeable's contract (scratch-tools pages/placeables.md, part 5, the placeable's half: 1 to 8 and 11), each property
//! asked where a player, a script or a save meets it: a use, a script command, the pick, the model's asks, the door's fade,
//! the walk grid's cells under it, a load.

use super::contract_support::*;
use crate::game::carry_out::use_object;
use crate::math::Vec3;
use crate::scripting::commands::names::{SET_PLACEABLE_HEALTH, SET_TRAP_DETECTED};
use crate::world::objects::door::OPEN_DOOR_ALPHA;

/// Contract 1 (`CSSubActionHandler::UseObject` 0x007A78F0, `CCPlaceable::GetAction` 0x0074C720): a use names one of the two
/// actions of the current state or fails (-1) with no event and nothing stored; a Destroy on a plot object is no action.
/// Exact.
#[test]
fn a_use_must_name_an_action_the_state_offers() {
    /// (case, the state, plot, the action asked, whether the use is taken)
    const CASES: &[(&str, i32, bool, i32, bool)] = &[
        ("the locked door's Unlock", LOCKED, false, UNLOCK, true),
        ("an Open on a locked door", LOCKED, false, OPEN, false),
        ("the closed door's first action", CLOSED, false, OPEN, true),
        ("the closed door's second action", CLOSED, false, DESTROY, true),
        ("a Destroy on a plot door", CLOSED, true, DESTROY, false),
        ("nothing on a destroyed door", DESTROYED, false, OPEN, false),
    ];
    for &(case, s, plot, action, taken) in CASES {
        let (mut w, p, user) = stage(DOOR, s);
        if plot {
            w.get_mut(p).unwrap().state.insert("plot", 1);
        }
        let answer = use_object(&mut w, Some(&DOORS), p, user, action);
        assert_eq!(answer == 1, taken, "{case}: the answer {answer}");
        assert_eq!(
            action_in_use(&mut w, p),
            Value::Int(if taken { action } else { 0 }),
            "{case}"
        );
        assert_eq!(events(&mut w, EVENT_USE).len(), usize::from(taken), "{case}");
    }
}

/// Contract 1 (0x007A78F0): a use taken queues USE to the placeable, its creator the user, its int 0 1 when the user stands
/// on the side the placeable faces. Exact.
#[test]
fn a_use_tells_the_script_who_used_it_and_from_which_side() {
    for (user_at, front) in [(Vec3::new(0.0, 1.0, 0.0), 1), (Vec3::new(0.0, -1.0, 0.0), 0)] {
        let (mut w, p, user) = stage(DOOR, CLOSED);
        w.get_mut(p).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        w.get_mut(user).unwrap().position = user_at;
        use_object(&mut w, Some(&DOORS), p, user, OPEN);
        let used = events(&mut w, EVENT_USE);
        assert_eq!(used.len(), 1);
        assert_eq!((used[0].target, used[0].creator, used[0].ints[0]), (p, user, front));
    }
}

/// Contract 1 (0x007A78F0): a creature using a placeable whose TrapFlag is 1 springs the trap: TRAP_TRIGGERED, the user
/// its creator, and no USE. Exact.
#[test]
fn a_trapped_placeable_used_springs_its_trap_in_place_of_the_use() {
    let (mut w, p, user) = stage(CHEST, CLOSED);
    w.get_mut(p).unwrap().state.insert(crate::game::traps::TRAP_FLAG, 1);
    assert_eq!(use_object(&mut w, Some(&DOORS), p, user, OPEN), 1);
    let due = w.take_due_for_test();
    let kinds: Vec<(i32, u32)> = due.iter().map(|(_, e)| (e.kind, e.creator)).collect();
    assert_eq!(kinds, [(EVENT_TRAP_TRIGGERED, user)]);
}

/// Contract 2 (`ForScript_SetPlaceableActionResult` 0x0074FC10, `PlaceableStateTable::GetActionResult` 0x00A3BB10): on
/// success the state becomes the row's result for the action (the variation's with the variation); a failure, an action
/// the row has not, or a result of none changes nothing; GetPlaceableAction answers 0 afterwards in every case. Exact.
#[test]
fn the_scripts_answer_to_a_use_moves_the_state_by_the_row() {
    /// (case, the state, the action, success, variation, the state after)
    const CASES: &[(&str, i32, i32, bool, bool, i32)] = &[
        ("an unlock that succeeds", LOCKED, UNLOCK, true, false, CLOSED),
        ("an unlock that fails", LOCKED, UNLOCK, false, false, LOCKED),
        ("an open", CLOSED, OPEN, true, false, OPENED),
        ("an open with the variation", CLOSED, OPEN, true, true, OPENED_AWAY),
        ("an action the row has not", OPENED, OPEN, true, false, OPENED),
        ("the action of none", OPENED, 0, true, false, OPENED),
    ];
    for &(case, s, action, success, variation, after) in CASES {
        let (mut w, p, _) = stage(DOOR, s);
        w.get_mut(p).unwrap().placeable.as_mut().unwrap().begin_use(action);
        action_result(&mut w, p, action, success, variation);
        assert_eq!(state(&mut w, p), Value::Int(after), "{case}");
        assert_eq!(action_in_use(&mut w, p), Value::Int(0), "{case}");
    }
}

/// Contract 3 (0x0074F9D0): before SetPlaceableState returns, GetPlaceableState answers the new state, 0 for one at or past
/// the table's rows; the model is asked for the transition [old][new] then the new idle; the same state asks nothing.
/// Exact.
#[test]
fn a_state_set_is_answered_at_once_and_its_transition_asked() {
    let (mut w, p, _) = stage(DOOR, CLOSED);
    set_state(&mut w, p, OPENED);
    assert_eq!(state(&mut w, p), Value::Int(OPENED));
    assert_eq!(
        look(&w, p),
        Some(Look::Transition {
            from: CLOSED,
            to: OPENED
        })
    );
    let asked = w.get(p).unwrap().placeable.as_ref().unwrap().look();
    set_state(&mut w, p, OPENED);
    assert_eq!(
        w.get(p).unwrap().placeable.as_ref().unwrap().look(),
        asked,
        "the same state asks nothing"
    );
    set_state(&mut w, p, STATES);
    assert_eq!(state(&mut w, p), Value::Int(0), "past the rows");
}

/// Contract 3 (0x0074F9D0, `IsUsableNow` 0x00750F90, `OnAnimEventAnimationDone` 0x0074D200): while a transition that does
/// not loop plays the placeable cannot be used; its end makes it usable; a looping one never stops it. Exact.
#[test]
fn a_placeable_cannot_be_used_while_its_transition_plays() {
    let usable = |w: &World, p| super::is_usable_now(w.get(p).unwrap());
    let (mut w, p, _) = stage(DOOR, CLOSED);
    set_state(&mut w, p, OPENED);
    assert!(!usable(&w, p), "closed to opened does not loop");
    super::placeable_animation_done(&mut w, Some(&DOORS), p);
    assert!(usable(&w, p), "its end");
    set_state(&mut w, p, CLOSED);
    assert!(usable(&w, p), "opened to closed loops");
}

/// Contract 3 (0x0074F9D0, `OnItemAdded` 0x0074BE00): a state that offers no action leaves the placeable not interactive
/// from then on; a later state with actions does not give it back; an item added does. Exact.
#[test]
fn a_state_with_no_action_ends_the_use_until_an_item_comes() {
    let (mut w, p, _) = stage(CHEST, CLOSED);
    set_state(&mut w, p, DESTROYED);
    assert!(!interactive(&w, p));
    set_state(&mut w, p, OPENED);
    assert!(!interactive(&w, p), "a state with actions does not give it back");
    let item = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(p).unwrap().inventory.push(item);
    let mut f = doors(&mut w);
    f.placeable_on_item_added(p);
    assert!(interactive(&w, p));
}

/// Contract 3 and 5 (0x0074F9D0, `ApplyWalkPatch` 0x0074DBA0, `SetActive` 0x0074F200, `SetCurrentHealth` 0x0074E8E0,
/// `CCPlaceable::RemoveFromArea` 0x00750A60): the walk grid holds the state's patch when the command returns: the new
/// state's after a state change, none after a deactivation, none for one dead of a type removed when dead, none once it
/// is out of its area. Exact.
#[test]
fn the_walk_patch_follows_the_state_and_the_placeables_life() {
    let (mut w, p, _) = stage(REMOVED_DOOR, CLOSED);
    on_grid(&mut w, p, true, true);
    assert_eq!(under(&w, p).0, SHUT_KIND);
    set_state(&mut w, p, OPENED);
    assert_eq!(under(&w, p).0, OPEN_KIND, "the new state's patch");
    set_state(&mut w, p, CLOSED);
    assert_eq!(under(&w, p).0, SHUT_KIND, "shut again");
    w.set_active(p, false);
    assert_eq!(under(&w, p).0, OPEN_KIND, "inactive");
    w.set_active(p, true);
    assert_eq!(under(&w, p).0, SHUT_KIND, "active again");
    call(&mut w, SET_PLACEABLE_HEALTH, &[Value::Object(p), Value::Int(0)]);
    assert_eq!(under(&w, p).0, OPEN_KIND, "dead, of a type removed when dead");
    let (mut w, p, _) = stage(DOOR, CLOSED);
    on_grid(&mut w, p, true, false);
    let area = w.get(p).unwrap().area;
    w.remove_object(p);
    let g = w.walk_grid(area).unwrap();
    assert!(
        (0..g.rows).all(|r| (0..g.columns).all(|c| g.kind(r, c) != SHUT_KIND)),
        "out of its area"
    );
}

/// Contract 3, the exe's own way (0x0074F9D0 at 0x0074FB27 and 0x0074FB4E, with no test of activity): an inactive
/// placeable in an area whose state is set has the new state's patch stamped. Exact.
#[test]
fn an_inactive_placeables_state_change_stamps_its_new_patch() {
    let (mut w, p, _) = stage(DOOR, OPENED);
    on_grid(&mut w, p, true, false);
    w.set_active(p, false);
    assert_eq!(under(&w, p).0, OPEN_KIND);
    set_state(&mut w, p, CLOSED);
    assert_eq!(under(&w, p).0, SHUT_KIND, "stamped though inactive");
}

/// Contract 7 (0x0074FBD0 over `StampPlaceablePatch` 0x00A46E60): SetTrapDetected with a new value counts the cells under
/// the current state's patch one up (not 0) or one down (0), within 0 to 3, when the command returns; the same value
/// again does nothing. Exact.
#[test]
fn a_trap_detected_counts_the_cells_under_it_when_the_command_returns() {
    let (mut w, p, _) = stage(CHEST, CLOSED);
    on_grid(&mut w, p, false, false);
    let detect = |w: &mut World, d: i32| {
        call(w, SET_TRAP_DETECTED, &[Value::Object(p), Value::Int(d)]);
        under(w, p).1
    };
    assert_eq!(detect(&mut w, 1), 1);
    assert_eq!(detect(&mut w, 1), 1, "the same value");
    assert_eq!(detect(&mut w, 2), 2, "another value");
    assert_eq!(detect(&mut w, 0), 1);
    assert_eq!(detect(&mut w, 0), 1, "the same value");
}

/// Contract 4 (`DoorBlocks` 0x0074BCC0): a door cuts the sight between its rooms exactly while it is active and its state's
/// BlockVis is set. Exact.
#[test]
fn a_door_blocks_while_active_and_shut() {
    /// (case, the state, active, blocks)
    const CASES: &[(&str, i32, bool, bool)] = &[
        ("shut", CLOSED, true, true),
        ("locked", LOCKED, true, true),
        ("open", OPENED, true, false),
        ("shut and inactive", CLOSED, false, false),
    ];
    for &(case, s, active, blocks) in CASES {
        let (mut w, p, _) = stage(DOOR, s);
        w.get_mut(p).unwrap().active = active;
        assert_eq!(
            crate::world::objects::door::door_blocks(&w, Some(&DOORS), p),
            blocks,
            "{case}"
        );
    }
}

/// Contract 4 (`UpdateDoorCollision` 0x0074E850 from 0x0074F9D0, `ShowRoofsForScene` 0x006403F0): a door's fade is written
/// in the state change, 0.6 open and 1.0 shut, opaque in a conversation or cutscene; an alpha effect written since stays
/// until the next of the three calls; a scene's end draws it by its state. A chest is never written. Exact.
#[test]
fn a_doors_fade_is_written_at_its_state_change_and_the_scenes_edges() {
    const EFFECT: f32 = 0.25;
    let fade = |w: &World, p: u32| w.get(p).unwrap().fade_scale;
    let (mut w, p, _) = stage(DOOR, CLOSED);
    set_state(&mut w, p, OPENED);
    assert_eq!(fade(&w, p), OPEN_DOOR_ALPHA);
    w.get_mut(p).unwrap().fade_scale = EFFECT;
    assert_eq!(fade(&w, p), EFFECT, "nothing writes it between the calls");
    set_state(&mut w, p, CLOSED);
    assert_eq!(fade(&w, p), 1.0);
    set_state(&mut w, p, OPENED);
    // A conversation begins: the door is drawn opaque through it, and by its state after it.
    w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Dialog);
    let mut f = doors(&mut w);
    f.show_doors_for_scene(false);
    assert_eq!(fade(&w, p), 1.0, "in the scene");
    let mut f = doors(&mut w);
    f.show_doors_for_scene(true);
    assert_eq!(fade(&w, p), OPEN_DOOR_ALPHA, "the scene's end");

    let (mut w, chest, _) = stage(CHEST, CLOSED);
    w.get_mut(chest).unwrap().fade_scale = EFFECT;
    set_state(&mut w, chest, OPENED);
    assert_eq!(fade(&w, chest), EFFECT, "not a door");
}

/// Contract 7 (`ForScript_SetTrapDetected` 0x0074FBD0, `CCObject::UpdateGlow` 0x006965E0): SetTrapDetected stores the word,
/// and the placeable glows as a trap while it is set. Exact.
#[test]
fn a_trap_detected_glows_as_a_trap() {
    use crate::world::interact::{GlowLevel, GlowMarks, update_glow};
    let glow = |w: &World, p: u32| update_glow(w.get(p).unwrap(), true, true, GlowMarks::default());
    let (mut w, p, _) = stage(CHEST, CLOSED);
    call(&mut w, SET_TRAP_DETECTED, &[Value::Object(p), Value::Int(1)]);
    assert_eq!(glow(&w, p), GlowLevel::Trapped);
    call(&mut w, SET_TRAP_DETECTED, &[Value::Object(p), Value::Int(0)]);
    assert_eq!(glow(&w, p), GlowLevel::None);
}

/// Contract 11 (`LoadFromStruct` 0x0074FE30, `OnModelReady` 0x00751FB0): a placeable loaded keeps its state with nothing in
/// use and no transition playing; its model's arrival plays the state's idle at once and destroys a dead one of a type
/// removed when dead. Exact.
#[test]
fn a_loaded_placeable_shows_its_state_at_once() {
    let (mut w, p, _) = stage(REMOVED_DOOR, OPENED);
    w.get_mut(p).unwrap().placeable.as_mut().unwrap().begin_use(CLOSE);
    w.get_mut(p).unwrap().placeable.as_mut().unwrap().load(OPENED);
    assert_eq!(state(&mut w, p), Value::Int(OPENED));
    assert_eq!(action_in_use(&mut w, p), Value::Int(0));
    let mut f = doors(&mut w);
    f.on_model_ready(p, false);
    assert_eq!(look(&w, p), Some(Look::Idle { state: OPENED }));
    assert!(super::is_usable_now(w.get(p).unwrap()));
    assert!(!w.get(p).unwrap().destroy_pending, "alive");

    let (mut w, dead, _) = stage(REMOVED_DOOR, DESTROYED);
    w.get_mut(dead).unwrap().state.insert("health", 0);
    let mut f = doors(&mut w);
    f.on_model_ready(dead, false);
    assert!(
        crate::world::destroy::due_at(&w, dead).is_some(),
        "a dead one of a type removed when dead"
    );
}
