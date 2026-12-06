//! The party's requirements: the selection (`CCParty` +0x184) and the controlled creature derived from it (`CCPlayer`
//! +0x5C), the ways the player and scripts change them, the bar the interface reads, and the purse's event.

use super::*;
use crate::ai::ai_level::update_all_ai_levels;
use crate::game::party::member_gui_stats::PARTY_MONEY_CHANGED;
use crate::game::party::membership::{get_party, join_new_game, set_leader};
use crate::game::party::party_bar::{PartyBar, party_bar};
use crate::game::party::selection::{
    CYCLE_NEXT, CYCLE_PREVIOUS, ON_SELECT, SELECTION_CLICK, append_to_selection, current_area, get_controlled_area,
    get_controlled_creature_area, handle_message_select_party_member_index_message,
    handle_message_select_party_member_under_cursor_message, is_object_in_member_room, select_all,
    select_all_controllable, take_input_group_refreshes,
};
use crate::game::party::tests_support::{party_of, party_of_three};
use crate::gui::sound::SoundRequest;
use crate::save::contract_tests::{loaded, standing};
use crate::scripting::commands::names::SET_CONTROLLABLE;
use crate::scripting::machine::{Host, Machine};
use crate::scripting::value::Value;
use crate::test_support::set_health;
use crate::test_support::trace::{Seen, Trace, seen};

/// Fixture: an id no object has.
const GONE: u32 = 0x7FFF_0000;

/// script.ldf's `EVENT_TYPE_TRAINING_SELECT_CHARACTER`, what `SetSelection` sends the training mode (`SendEvent(0x424,
/// 0)` at 0x00636B73).
const TRAINING_SELECT_CHARACTER: i32 = 0x424;

/// The hero and two members `a` and `b`, in that order, in the hero's area, the hero controlled.
fn three() -> (World, u32, u32, u32) {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    let b = follower(&mut w, "b", ACTIVE);
    assert_eq!((members(&w), selection(&w)), (vec![hero, a, b], vec![hero]));
    (w, hero, a, b)
}

/// A creature selected with others and then destroyed: the selection as it stands no longer has it.
fn selected_then_destroyed(w: &mut World, with: &[u32]) -> u32 {
    let s = stranger(w, "s");
    let mut ids = with.to_vec();
    ids.push(s);
    assert!(set_selection_list(w, &ids, true));
    assert!(w.destroy(s).is_some());
    s
}

/// The state `CCPlayer`'s constructor leaves (the controlled id -1, 0x0069D668) with members already in the party:
/// nobody selected and nobody ever controlled, set directly.
fn nobody_ever_controlled(w: &mut World) {
    w.party_state_mut().selection.put(&[]);
}

/// The Click the selection plays (`PlayGUISound(0x2B, "Click")` 0x00636B9D).
fn the_click() -> SoundRequest {
    SoundRequest::Gui {
        row: SELECTION_CLICK,
        column: "Click",
    }
}

/// How many Clicks were played since the last look, taken.
fn clicks(w: &mut World) -> usize {
    let n = w
        .told::<crate::gui::sound::SoundRequest>()
        .iter()
        .filter(|s| **s == the_click())
        .count();
    w.forget_told::<crate::gui::sound::SoundRequest>();
    n
}

/// Whether the interface was told the selection changed since the last look, taken.
fn told(w: &mut World) -> bool {
    w.party_state_mut().selection.take_changed()
}

/// Every event raised so far, dropped.
fn quiet(w: &mut World) {
    w.truncate_queue(0);
    w.take_raised_now();
}

/// A click's select, as `SelectCharacterMessage`, the cursor's and the centring messages make it (`Select` 0x00639E50).
fn click(w: &mut World, o: u32, add: bool) -> bool {
    select(&mut crate::scripting::delivery::functions(w).game, o, add)
}

/// What IsControlled answers for each.
fn is_controlled(w: &mut World, of: &[u32]) -> Vec<i32> {
    of.iter().map(|&o| ask(w, IS_CONTROLLED, o)).collect()
}

/// A script command run on a machine holding `stack` (its last cell on top) with `args` arguments.
fn run_on(w: &mut World, command: u16, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
    let mut m = Machine::default();
    for v in stack {
        m.push(v.clone());
    }
    let r = Host::call(&mut crate::scripting::delivery::functions(w), &mut m, command, args);
    (r, m.stack().to_vec())
}

fn controllable(w: &World, o: u32) -> Option<i32> {
    Some(i32::from(w.creature_data(o).control.controllable))
}

// Control is the selection's first.

/// Whenever the selection changes, the party shall immediately make its first creature the controlled one
/// GetMainControlled answers, and IsControlled answer 1 exactly for the selected. [OnSelectionChanged 0x00637220,
/// CCPlayer::SetControlled 0x0069D540, IsControlled 0x006316D0]
#[test]
fn the_controlled_creature_is_the_first_selected() {
    type Change = fn(&mut World, [u32; 3]);
    // (case, the change, the selection after as indices of [hero, a, b])
    let cases: [(&str, Change, &[usize]); 7] = [
        (
            "a box of a then b",
            |w, [_, a, b]| assert!(set_selection_list(w, &[a, b], true)),
            &[1, 2],
        ),
        (
            "a box of b then a",
            |w, [_, a, b]| assert!(set_selection_list(w, &[b, a], true)),
            &[2, 1],
        ),
        (
            "made one creature",
            |w, [_, _, b]| assert!(set_selection(w, b, false)),
            &[2],
        ),
        ("a click", |w, [_, a, _]| assert!(click(w, a, false)), &[1]),
        (
            "added with the modifier",
            |w, [h, _, _]| assert!(click(w, h, true)),
            &[1, 0],
        ),
        ("select all", |w, _| select_all(w), &[1, 0, 2]),
        ("the first deselected", |w, [_, a, _]| deselect(w, a), &[0, 2]),
    ];
    let (mut w, hero, a, b) = three();
    let all = [hero, a, b];
    for (case, change, after) in cases {
        change(&mut w, all);
        let expected: Vec<u32> = after.iter().map(|&i| all[i]).collect();
        assert_eq!(selection(&w), expected, "{case}");
        assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), expected[0], "{case}");
        let flags: Vec<i32> = all.iter().map(|o| i32::from(expected.contains(o))).collect();
        assert_eq!(is_controlled(&mut w, &all), flags, "{case}");
    }
}

/// When the selection is read, the party shall immediately answer the selected creatures in the order selected, none
/// destroyed since. [RebuildSelectedCreatures 0x00635B40, FillSelectedCreatures 0x00635A90, ~CCCreature 0x006BAFE0]
#[test]
fn the_selection_lists_the_selected_in_the_order_selected() {
    let (mut w, hero, a, b) = three();
    assert!(set_selection_list(&mut w, &[b, hero, a], true));
    assert_eq!(selection(&w), [b, hero, a], "the order selected");
    selected_then_destroyed(&mut w, &[a, b]);
    assert_eq!(
        selection(&w),
        [a, b],
        "a creature destroyed is not listed, those after it are"
    );
    assert!(set_selection_list(&mut w, &[hero], true));
    assert_eq!(selection(&w), [hero], "a new list replaces the old");
}

/// When control passes from one creature to another, the party shall immediately give the new controlled creature the
/// controlled AI level and the old one a member's, and clear no command of either. [SetSelection 0x006368F0,
/// CCPlayer::SetControlled 0x0069D540, 0x0069D5C2, 0x0069D5CE]
#[test]
fn a_switch_of_control_keeps_both_commands_and_gives_both_ai_levels() {
    type Change = fn(&mut World, [u32; 3]);
    // (case, the change, who is controlled after, as an index of [hero, a, b])
    let cases: [(&str, Change, usize); 4] = [
        (
            "made one creature",
            |w, [_, a, _]| assert!(set_selection(w, a, false)),
            1,
        ),
        ("a box", |w, [h, _, b]| assert!(set_selection_list(w, &[b, h], true)), 2),
        ("the first deselected", |w, [_, _, b]| deselect(w, b), 0),
        ("a click", |w, [_, a, _]| assert!(click(w, a, false)), 1),
    ];
    let (mut w, hero, a, b) = three();
    let all = [hero, a, b];
    for o in all {
        w.orders_mut(o)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData::default());
    }
    update_all_ai_levels(&mut w);
    let mut before = hero;
    for (case, change, now) in cases {
        change(&mut w, all);
        let now = all[now];
        assert_eq!(controlled(w.party_state()), now, "{case}");
        assert_eq!(
            (ai_level(&w, now), ai_level(&w, before)),
            (AI_CONTROLLED, AI_MEMBER),
            "{case}"
        );
        assert_eq!(all.map(|o| w.orders(o).unwrap().commands.len()), [1, 1, 1], "{case}");
        before = now;
    }
}

/// When the selection empties, the party shall immediately keep the last controlled creature as GetMainControlled's
/// answer, IsControlled answering 0 for everyone. [CCPlayer::SetControlled 0x0069D554]
#[test]
fn an_emptied_selection_keeps_the_last_controlled_creature() {
    type Change = fn(&mut World, [u32; 3]);
    // (case, the change that empties the selection)
    let cases: [(&str, Change); 3] = [
        ("made no object", |w, _| {
            assert!(!set_selection(w, OBJECT_INVALID, false))
        }),
        ("made a placeable", |w, _| {
            let p = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
            assert!(!set_selection(w, p, false));
        }),
        ("a load's saved id of no creature", |w, [h, _, _]| {
            restore_selected(w, GONE, h)
        }),
    ];
    for (case, change) in cases {
        let (mut w, hero, a, b) = three();
        assert!(set_selection(&mut w, a, false));
        change(&mut w, [hero, a, b]);
        assert!(selection(&w).is_empty(), "{case}");
        assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), a, "{case}");
        assert_eq!(is_controlled(&mut w, &[hero, a, b]), [0, 0, 0], "{case}");
    }
}

/// In a new party, before anyone is selected, GetMainControlled shall immediately answer OBJECT_INVALID and
/// IsControlled 0. [CCPlayer 0x0069D668, ControlledCreatureId 0x00606F10]
#[test]
fn a_new_party_controls_no_one() {
    let (mut w, hero) = hero_alone();
    w.create_party();
    assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), OBJECT_INVALID, "a new party");
    assert_eq!(is_controlled(&mut w, &[hero]), [0]);
}

/// When a creature leaves an area, the area shall immediately queue EXIT for it only if it is the controlled creature
/// and its object is still there. [CCArea::RemoveObject 0x0068B050, 0x0068B0FE, 0x0068B115, CCPlayer::GetControlledCreature 0x0069D2E0]
#[test]
fn an_area_hears_the_controlled_creature_leave() {
    let (mut w, hero, a, _) = three();
    let area = w.place(hero).unwrap().area;
    assert!(set_selection_list(&mut w, &[a], true));
    assert!(!w.area_hears_exit(hero, area), "the hero, not controlled");
    assert!(w.area_hears_exit(a, area), "the controlled member");
    let s = stranger(&mut w, "s");
    assert!(set_selection(&mut w, s, false));
    assert!(w.destroy(s).is_some());
    assert!(!w.area_hears_exit(hero, area), "the controlled id names no object");
    assert!(!w.area_hears_exit(s, area), "the controlled id itself, its object gone");
}

/// When control passes to a creature standing in another area, the party shall immediately make that area the current
/// one, so its objects' AI levels are chosen again (a placeable there 1). [CCPlayer::SetControlled
/// 0x0069D5D2-0x0069D5DC, CCArea::SetCurrent 0x006880E0]
#[test]
fn control_in_another_area_makes_it_current() {
    let (mut w, _, _, b) = party_of_three();
    let there = w.add(ObjectType::Area, "there", "there", 0, Vec3::ZERO);
    w.put_in_area(b, there);
    let p = w.add(ObjectType::Placeable, "p", "", there, Vec3::ZERO);
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 1;
    }
    w.activity_mut(p).unwrap().ai_level.level = 0;
    assert!(set_selection_list(&mut w, &[b], true));
    assert_eq!(controlled(w.party_state()), b);
    assert_eq!(ai_level(&w, p), 1);
}

/// When a script or the engine asks the controlled creature's area, the party shall immediately answer the area the
/// controlled creature stands in, or none. [ScriptBackend::GetControlledArea 0x0062FD10,
/// CClientExoApp::GetControlledCreatureArea 0x005D6B30, CCModule::CurrentArea 0x005FE470, GetAreaById 0x005D5960,
/// CCObject::Area 0x00695180]
#[test]
fn the_controlled_creatures_area_is_asked_of_the_controlled_creature() {
    let areas = |w: &World| (get_controlled_area(w), get_controlled_creature_area(w), current_area(w));
    let (mut w, hero, a, _) = three();
    let here = w.place(hero).unwrap().area;
    let there = w.add(ObjectType::Area, "there", "there", w.module(), Vec3::ZERO);
    w.put_in_area(a, there);
    assert_eq!(areas(&w), (Some(here), Some(here), Some(here)), "the hero controlled");
    assert!(set_selection_list(&mut w, &[a, hero], true));
    assert_eq!(
        areas(&w),
        (Some(there), Some(there), Some(there)),
        "a member controlled"
    );
    let stage = w.add(ObjectType::Area, "char_stage", "char_stage", 0, Vec3::ZERO);
    w.module_lists_mut().stage_area = Some(stage);
    assert_eq!(
        areas(&w),
        (Some(there), Some(there), Some(stage)),
        "the stage switched to"
    );
    w.module_lists_mut().stage_area = None;
    let module = w.module();
    for (case, id) in [("no object", 99_999), ("the module", module)] {
        w.put_in_area(a, id);
        assert_eq!(get_controlled_area(&w), None, "{case}");
    }
    let placeable = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
    for (case, id) in [
        ("none", OBJECT_INVALID),
        ("a placeable", placeable),
        ("never made", placeable + 1000),
    ] {
        w.put_in_area(a, id);
        assert_eq!(get_controlled_creature_area(&w), None, "{case}");
    }
    let s = stranger(&mut w, "s");
    assert!(set_selection(&mut w, s, false));
    assert!(w.destroy(s).is_some());
    assert_eq!(areas(&w).0, None, "the controlled creature destroyed");
    assert_eq!(areas(&w).1, None, "the controlled creature destroyed");

    let (mut w, hero) = hero_alone();
    w.create_party();
    assert_eq!(areas(&w), (None, None, None), "nobody controlled");
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(hero)]);
    assert!(members(&w).is_empty());
    let here = w.place(hero).unwrap().area;
    assert_eq!(areas(&w), (None, Some(here), Some(here)), "an empty active party");
}

// The click's select.

/// When the player clicks a controllable living creature, the party shall immediately make it the whole selection and
/// play the Click. [Select 0x00639E50, SelectCharacterMessage 0x00639F90, SelectPartyMemberUnderCursorMessage
/// 0x0070C0B0, CenterOnObjectUnderCursorMessage 0x0070C100, CenterOnObjectMessage 0x0070C140]
#[test]
fn a_click_selects_the_creature_alone_and_runs_on_select_at_once() {
    type Entry = fn(&mut World, u32) -> bool;
    // (case, the way in)
    let entries: [(&str, Entry); 2] = [
        ("a click", |w, o| click(w, o, false)),
        ("the cursor's message", |w, o| {
            handle_message_select_party_member_under_cursor_message(
                &mut crate::scripting::delivery::functions(w).game,
                o,
                false,
            )
        }),
    ];
    for (case, entry) in entries {
        let (mut w, hero, a, b) = three();
        assert!(set_selection_list(&mut w, &[hero, b], true));
        clicks(&mut w);
        assert!(entry(&mut w, a), "{case}: taken");
        assert_eq!((selection(&w), controlled(w.party_state())), (vec![a], a), "{case}");
        assert_eq!(clicks(&mut w), 1, "{case}");
    }
}

/// When a click changes the selection, the party shall immediately run ON_SELECT (89) on the creature clicked, it the
/// creator and the target, before the call returns. [Select 0x00639E50, 0x00639F34-0x00639F58]
#[test]
fn a_click_that_changes_the_selection_runs_on_select_at_once() {
    type Entry = fn(&mut World, u32) -> bool;
    // (case, the way in)
    let entries: [(&str, Entry); 2] = [
        ("a click", |w, o| click(w, o, false)),
        ("the cursor's message", |w, o| {
            handle_message_select_party_member_under_cursor_message(
                &mut crate::scripting::delivery::functions(w).game,
                o,
                false,
            )
        }),
    ];
    for (case, entry) in entries {
        let (mut w, hero, a, b) = three();
        assert!(set_selection_list(&mut w, &[hero, b], true));
        quiet(&mut w);
        let trace = Trace::run(&mut w, seen, |w| assert!(entry(w, a), "{case}"), 0, |_| {});
        let on_select = Seen::Delivered {
            to: a,
            kind: ON_SELECT,
            creator: a,
            ints: vec![],
        };
        trace.happened_immediately(&on_select);
        assert_eq!(trace.count(&on_select), 1, "{case}");
    }

    let (mut w, _, a, _) = three();
    quiet(&mut w);
    click(&mut w, a, false);
    let given = w.given_events();
    let (to, q) = given.iter().find(|(_, q)| q.event.kind == ON_SELECT).unwrap();
    assert_eq!((*to, q.event.target), (a, a));
    assert!(
        q.event.data.objects().is_empty() && q.event.data.ints().is_empty() && q.event.data.strings().is_empty(),
        "no data"
    );

    // The script ON_SELECT runs: SetLocalInt(OBJECT_SELF's member, "picked", 1), its write there on return.
    struct Table(std::sync::Arc<crate::scripting::machine::Script>);
    impl crate::scripting::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            (name == "sel").then(|| self.0.clone())
        }
    }
    use crate::scripting::machine::Op;
    let (mut w, _, a, _) = three();
    let ops = vec![
        Op::Const(I(1)),
        Op::Const(Value::String("picked".into())),
        Op::Const(O(a)),
        Op::Action {
            command: crate::scripting::commands::names::SET_LOCAL_INT,
            args: 3,
        },
        Op::Retn,
    ];
    let mut table = Table(std::sync::Arc::new(crate::scripting::machine::Script::assemble(
        "sel", ops,
    )));
    w.script_state_mut(a).unwrap().script = "sel".into();
    crate::test_support::declare_ints(&mut w, a, &["picked"]);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut table);
    assert!(select(&mut f.game, a, false));
    assert_eq!(w.script_state(a).unwrap().locals.ints.get("picked").copied(), Some(1));
}

/// When the selection changes by any way but a click's select, the party shall never run ON_SELECT. [Select 0x00639E50,
/// the one caller of RunEventScript for ON_SELECT, 0x00639F58]
#[test]
fn only_a_clicks_select_raises_on_select() {
    let (mut w, hero, a, b) = three();
    assert!(click(&mut w, a, false));
    quiet(&mut w);
    let changes = |w: &mut World| {
        click(w, a, false);
        select_next(w, CYCLE_NEXT);
        call(w, hero, SET_PRIMARY_CONTROLLED, &[O(hero)]);
        click(w, b, true);
        set_selection_list(w, &[a], true);
        set_state(w, a, AVAILABLE);
    };
    let trace = Trace::run(&mut w, seen, changes, 0, |_| {});
    for o in [hero, a, b] {
        trace.never(&Seen::Delivered {
            to: o,
            kind: ON_SELECT,
            creator: o,
            ints: vec![],
        });
    }
}

/// If the player clicks an uncontrollable, dead or no creature, then the party shall immediately leave the selection
/// and control as they are, with no Click and no ON_SELECT. [Select 0x00639E83-0x00639EA6,
/// SelectPartyMemberUnderCursorMessage 0x0070C0D2, CenterOnObjectMessage 0x0070C15C]
#[test]
fn a_click_on_what_cannot_be_selected_changes_nothing() {
    let (mut w, hero, a, b) = three();
    w.creature_data_mut(a).control.controllable = false;
    w.set_dead_for_test(b, true);
    quiet(&mut w);
    clicks(&mut w);
    // (case, the creature clicked)
    for (case, o) in [("uncontrollable", a), ("dead", b), ("no creature", GONE)] {
        for add in [false, true] {
            assert!(!click(&mut w, o, add), "{case} add {add}");
            assert!(handle_message_select_party_member_under_cursor_message(
                &mut crate::scripting::delivery::functions(&mut w).game,
                o,
                add
            ));
            assert_eq!(
                (selection(&w), controlled(w.party_state())),
                (vec![hero], hero),
                "{case} add {add}"
            );
        }
    }
    assert!(on_selects(&w).is_empty());
    assert_eq!(clicks(&mut w), 0);
}

/// If the player clicks the creature that is already the whole selection, then the party shall immediately change
/// nothing and tell no one. [Select 0x00639F09, SetSelection 0x00636955-0x00636982]
#[test]
fn a_click_on_the_whole_selection_changes_nothing() {
    let (mut w, hero, a, _) = three();
    w.party_state_mut().catch_up.insert(a, 1.0);
    take_input_group_refreshes(&mut w);
    told(&mut w);
    clicks(&mut w);
    quiet(&mut w);
    let serial = w.party_state().selection.serial();
    assert!(click(&mut w, hero, false));
    assert!(!set_selection(&mut w, hero, true));
    assert!(on_selects(&w).is_empty());
    assert_eq!(clicks(&mut w), 0);
    assert!(!told(&mut w));
    assert!(take_input_group_refreshes(&mut w).is_empty());
    assert_eq!(w.party_state().selection.serial(), serial);
    assert_eq!(w.party_state().catch_up.get(&a), Some(&1.0));
    restore_selected(&mut w, hero, hero);
    assert_eq!(
        w.party_state().selection.serial(),
        serial,
        "a load's restore of the same"
    );
    assert_eq!(selection(&w), [hero]);
}

/// When the player clicks with the modifier, the party shall immediately append a creature not selected, or take a
/// selected one out where others are selected, without the Click or ON_SELECT. [Select 0x00639EB9, 0x00639ED7,
/// 0x00639EE7-0x00639EF0, AppendToSelection 0x006355A0, SelectPartyMemberUnderCursorMessage 0x0070C0B0]
#[test]
fn a_click_with_the_modifier_adds_or_takes_out() {
    let (mut w, hero, a, b) = three();
    quiet(&mut w);
    clicks(&mut w);
    // (case, the creature clicked, the selection after, controlled after)
    let steps = [
        ("the only one selected", hero, vec![hero], hero),
        ("appended", b, vec![hero, b], hero),
        ("appended last", a, vec![hero, b, a], hero),
        ("one not first taken out", b, vec![hero, a], hero),
        ("the first taken out", hero, vec![a], a),
    ];
    for (case, o, after, now) in steps {
        assert!(click(&mut w, o, true), "{case}");
        assert_eq!((selection(&w), controlled(w.party_state())), (after, now), "{case}");
    }
    assert!(handle_message_select_party_member_under_cursor_message(
        &mut crate::scripting::delivery::functions(&mut w).game,
        b,
        true
    ));
    assert_eq!(selection(&w), [a, b], "the cursor's message appends");
    w.set_dead_for_test(b, true);
    assert!(click(&mut w, b, true));
    assert_eq!(selection(&w), [a], "a dead creature selected is taken out");
    assert!(on_selects(&w).is_empty());
    assert_eq!(clicks(&mut w), 0);
}

/// When a creature is appended to the selection, the party shall immediately tell the interface the selection changed,
/// whether or not the creature was already selected; an id with no creature is not appended and tells nothing.
/// [AppendToSelection 0x006355A0: NotifyObservers after the pushes]
#[test]
fn an_append_tells_the_interface_even_of_a_creature_already_selected() {
    let (mut w, hero, a, _) = three();
    told(&mut w);
    assert!(append_to_selection(&mut w, a));
    assert!(told(&mut w), "a creature appended");
    assert!(append_to_selection(&mut w, a));
    assert!(told(&mut w), "a creature already selected");
    assert_eq!(selection(&w), [hero, a], "the second append adds nothing");
    assert!(!append_to_selection(&mut w, GONE));
    assert!(!told(&mut w), "an id with no creature");
}

/// When the player presses bar slot k's key, the party shall immediately select the bar's k-th member as a click does,
/// and no one for a dead member or a slot past the members. [SelectPartyMemberIndexMessage 0x00639FB0, 0x00639FE3,
/// 0x0063A00C, 0x0063A014, RebuildBar 0x00635B60]
#[test]
fn a_slot_key_selects_the_bars_member() {
    let slot = |w: &mut World, k: u16, add: bool| {
        assert!(handle_message_select_party_member_index_message(
            &mut crate::scripting::delivery::functions(w).game,
            k,
            add
        ));
    };
    let (mut w, hero, a, b) = three();
    assert!(set_selection_list(&mut w, &[hero, a], true));
    quiet(&mut w);
    slot(&mut w, 2, false);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![b], b),
        "slot 2 alone"
    );
    assert_eq!(on_selects(&w), [(b, b, b)]);
    slot(&mut w, 1, true);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![b, a], b),
        "slot 1 added"
    );
    slot(&mut w, 1, true);
    assert_eq!(selection(&w), [b], "slot 1 taken out");
    quiet(&mut w);
    for add in [false, true] {
        slot(&mut w, 3, add);
        assert_eq!(selection(&w), [b], "past the bar, add {add}");
    }
    assert!(on_selects(&w).is_empty());

    let (mut w, hero, a, b) = three();
    w.creature_data_mut(a).summon_link.is_summoned = true;
    slot(&mut w, 2, false);
    assert_eq!(selection(&w), [hero], "the bar one shorter with a summoned member");
    slot(&mut w, 1, false);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![b], b),
        "the slot after the summoned"
    );

    let (mut w, hero, a, _) = three();
    w.set_dead_for_test(a, true);
    slot(&mut w, 1, false);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![hero], hero),
        "a dead member's slot"
    );
}

// SetSelection.

/// When the selection is made one creature, the party shall immediately make it the whole selection, tell the interface
/// and reset every follower's catch-up, with the Click only when asked. [SetSelection 0x006368F0: 0x00636A1B,
/// 0x00636A7D-0x00636AAC, 0x00636B20, 0x00636B91, 0x00636B9D; ResetCatchUp 0x00760C60]
#[test]
fn making_the_selection_one_creature() {
    // (case, the selection before as indices of [hero, a, b], the id as an index or none, click; the answer, the
    // selection after, the controlled after, the input groups refreshed, the Clicks)
    type Case = (
        &'static str,
        &'static [usize],
        Option<usize>,
        bool,
        bool,
        &'static [usize],
        usize,
        &'static [usize],
        usize,
    );
    let cases: [Case; 6] = [
        (
            "one of several replaced",
            &[0, 1],
            Some(2),
            false,
            true,
            &[2],
            2,
            &[2],
            0,
        ),
        ("with the Click", &[0], Some(1), true, true, &[1], 1, &[1], 1),
        (
            "one among several narrowed",
            &[1, 0],
            Some(1),
            false,
            true,
            &[1],
            1,
            &[1],
            0,
        ),
        ("none", &[0, 1], None, true, false, &[], 0, &[], 0),
        ("none, no Click asked", &[1], None, false, false, &[], 1, &[], 0),
        (
            "the first of several again",
            &[2, 0],
            Some(2),
            true,
            true,
            &[2],
            2,
            &[2],
            1,
        ),
    ];
    for (case, before, id, with_click, answer, after, now, refreshed, played) in cases {
        let (mut w, hero, a, b) = three();
        let all = [hero, a, b];
        let ids: Vec<u32> = before.iter().map(|&i| all[i]).collect();
        assert!(set_selection_list(&mut w, &ids, true));
        w.party_state_mut().catch_up.insert(a, 1.0);
        take_input_group_refreshes(&mut w);
        told(&mut w);
        clicks(&mut w);
        let serial = w.party_state().selection.serial();
        let id = id.map_or(OBJECT_INVALID, |i| all[i]);
        assert_eq!(set_selection(&mut w, id, with_click), answer, "{case}");
        let after: Vec<u32> = after.iter().map(|&i| all[i]).collect();
        let refreshed: Vec<u32> = refreshed.iter().map(|&i| all[i]).collect();
        assert_eq!(
            (selection(&w), controlled(w.party_state())),
            (after, all[now]),
            "{case}"
        );
        assert_eq!(take_input_group_refreshes(&mut w), refreshed, "{case}");
        assert_eq!(clicks(&mut w), played, "{case}");
        assert!(told(&mut w), "{case}");
        assert_eq!(w.party_state().selection.serial(), serial + 1, "{case}");
        assert!(w.party_state().catch_up.is_empty(), "{case}");
    }
    let (mut w, hero) = hero_alone();
    let chest = w.add(
        ObjectType::Placeable,
        "chest",
        "",
        w.place(hero).unwrap().area,
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert!(!set_selection(&mut w, chest, true), "a placeable is no creature");
    assert!(selection(&w).is_empty());
    assert_eq!((controlled(w.party_state()), clicks(&mut w)), (hero, 0));
}

/// When the selection is made a creature other than the leader, the party shall immediately send the training mode
/// SELECT_CHARACTER (1060), to the creature controlled before. [SetSelection 0x00636B25-0x00636B73,
/// TutorialControl::SendEvent 0x00693290: genev_tutorial run at once on the controlled creature, the mode its int 0]
#[test]
fn selecting_another_than_the_leader_tells_the_training_mode() {
    use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, SET_LOCAL_INT};
    use crate::scripting::machine::{Op, Script};
    use std::sync::Arc;
    /// The installed machine's one script, `genev_tutorial`: it keeps the type and int 0 of the event it is run for in
    /// its OBJECT_SELF's locals "kind" and "int0".
    struct Tutorial(Arc<Script>);
    impl crate::scripting::events::Scripts for Tutorial {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| self.0.clone())
        }
    }
    let keep = |local: &str| {
        [
            Op::Const(Value::String(local.into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]
    };
    let ops = [
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
    ]
    .into_iter()
    .chain(keep("kind"))
    .chain([
        Op::Const(Value::Int(0)),
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        },
    ])
    .chain(keep("int0"))
    .chain([Op::Retn])
    .collect();
    let tutorial = Arc::new(Script::assemble(crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT, ops));
    // (case, whether the member is made the leader first)
    for (case, member_leads) in [("the hero leads", false), ("a member leads", true)] {
        let (mut w, area) = crate::test_support::world();
        let other = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        set_follower_state(&mut w, other, ACTIVE);
        let hero = w.hero();
        let (leader, another) = if member_leads { (other, hero) } else { (hero, other) };
        if member_leads {
            set_leader(&mut w, other);
        }
        crate::test_support::install_scripts(&mut w, Tutorial(tutorial.clone()), None);
        // What genev_tutorial keeps, declared on both as their templates declare their variables.
        for o in [hero, other] {
            crate::test_support::declare_ints(&mut w, o, &["kind", "int0"]);
        }
        w.interface_mut().training_mode = 2;
        w.interface_mut().tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: TRAINING_SELECT_CHARACTER,
            event: None,
        });
        let heard = |w: &World, o: u32| {
            let locals = &w.script_state(o).unwrap().locals.ints;
            (locals.get("kind").copied(), locals.get("int0").copied())
        };
        set_selection(&mut w, leader, false);
        assert_eq!(
            [heard(&w, hero), heard(&w, other)],
            [(Some(0), Some(0)); 2],
            "{case}: the leader: nothing heard, the declared values"
        );
        let before = controlled(w.party_state());
        set_selection(&mut w, another, false);
        assert_eq!(
            heard(&w, before),
            (Some(TRAINING_SELECT_CHARACTER), Some(2)),
            "{case}: to the creature controlled before"
        );
    }
}

// Cycling, deselecting, dying.

/// When the player asks for the next (previous) character, the party shall immediately make the whole selection the
/// bar's next (previous) controllable living member, wrapping, with the Click. [CycleSelection 0x00636CD0: 0x00636D35,
/// 0x00636D98, 0x00636DCE, 0x00636DE2, 0x00636DFB; SelectNextCharacterMessage 0x00636E20,
/// SelectPreviousCharacterMessage 0x00636E30]
#[test]
fn cycling_walks_the_bar() {
    let (mut w, m) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    clicks(&mut w);
    // (case, step, the selection after)
    for (case, step, after) in [
        ("next", CYCLE_NEXT, m[0]),
        ("next", CYCLE_NEXT, m[1]),
        ("next wraps to the first", CYCLE_NEXT, hero),
        ("previous wraps to the last", CYCLE_PREVIOUS, m[1]),
        ("previous", CYCLE_PREVIOUS, m[0]),
    ] {
        select_next(&mut w, step);
        assert_eq!(
            (selection(&w), controlled(w.party_state())),
            (vec![after], after),
            "{case}"
        );
        assert_eq!(clicks(&mut w), 1, "{case}");
    }

    let (mut w, m) = party_of(3, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    set_health(&mut w, m[0], 0.0);
    w.creature_data_mut(m[1]).control.controllable = false;
    select_next(&mut w, CYCLE_NEXT);
    assert_eq!(selection(&w), [m[2]], "past the dead and the uncontrollable");
    select_next(&mut w, CYCLE_PREVIOUS);
    assert_eq!(selection(&w), [hero], "back past both");

    let (mut w, m) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    select_all(&mut w);
    set_health(&mut w, m[0], 0.0);
    select_next(&mut w, CYCLE_NEXT);
    assert_eq!(selection(&w), [hero], "nobody else: the controlled creature alone");

    let (mut w, m) = party_of(4, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    let off_bar = m[3];
    assert!(!party_bar(&w).members.contains(&off_bar));
    for &o in &m[..3] {
        set_health(&mut w, o, 0.0);
    }
    assert!(set_selection_list(&mut w, &[hero, off_bar], true));
    select_next(&mut w, CYCLE_NEXT);
    assert_eq!(selection(&w), [hero], "the member off the bar is not reached");
    assert!(set_selection(&mut w, off_bar, false));
    told(&mut w);
    clicks(&mut w);
    for step in [CYCLE_NEXT, CYCLE_PREVIOUS] {
        select_next(&mut w, step);
        assert_eq!(selection(&w), [off_bar], "the controlled creature off the bar");
    }
    assert!(!told(&mut w));
    assert_eq!(clicks(&mut w), 0);

    let (mut w, _) = hero_alone();
    w.create_party();
    select_next(&mut w, CYCLE_NEXT);
    assert!(selection(&w).is_empty() && !told(&mut w), "nobody controlled");
}

/// When one of several selected creatures is deselected, the party shall immediately take it out, the rest in order,
/// and pass control to the new first. [Deselect 0x00639DB0: 0x00639DC5, 0x00639DD9, 0x00639E0C-0x00639E38; the death's
/// Deselect 0x007AB4C2, IsInParty 0x00631830]
#[test]
fn deselecting_one_of_several_takes_it_out() {
    let (mut w, hero, a, b) = three();
    assert!(set_selection_list(&mut w, &[hero, a, b], true));
    told(&mut w);
    deselect(&mut w, a);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![hero, b], hero),
        "one not first"
    );
    assert!(told(&mut w));
    w.set_dead_for_test(hero, true);
    on_death(&mut w, hero);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![b], b),
        "the first dying"
    );

    let (mut w, hero, a, _) = three();
    told(&mut w);
    deselect(&mut w, a);
    call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
    assert_eq!(selection(&w), [hero], "not selected");
    assert!(!told(&mut w), "not selected");
    let s = selected_then_destroyed(&mut w, &[hero, a]);
    told(&mut w);
    deselect(&mut w, s);
    assert_eq!(selection(&w), [hero, a], "destroyed since");
    assert!(!told(&mut w), "destroyed since");

    let (mut w, _, a, _) = three();
    let s = stranger(&mut w, "s");
    assert!(set_selection_list(&mut w, &[a, s], true));
    w.set_dead_for_test(s, true);
    on_death(&mut w, s);
    assert_eq!(selection(&w), [a, s], "a death outside the party");
}

/// When the only selected creature is deselected, the party shall immediately pass the selection to the next
/// controllable living member along the bar, wrapping, or keep it with none. [Deselect 0x00639DFA-0x00639DFE ->
/// CycleSelection 0x00636CD0]
#[test]
fn deselecting_the_only_one_selected_passes_control_along_the_bar() {
    let (mut w, hero) = hero_alone();
    let summoned = follower(&mut w, "summoned", ACTIVE);
    w.creature_data_mut(summoned).summon_link.is_summoned = true;
    let a = follower(&mut w, "a", ACTIVE);
    let b = follower(&mut w, "b", ACTIVE);
    w.creature_data_mut(b).control.controllable = false;
    set_selection(&mut w, a, false);
    w.set_dead_for_test(a, true);
    on_death(&mut w, a);
    assert_eq!(
        controlled(w.party_state()),
        hero,
        "past the uncontrollable, wrapping, the summoned passed over"
    );
    assert_eq!(leader(w.party_state()), hero);
    w.set_dead_for_test(hero, true);
    on_death(&mut w, hero);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![hero], hero),
        "nobody to take it: the corpse stays"
    );
    deselect(&mut w, hero);
    assert_eq!(controlled(w.party_state()), hero);

    let (mut w, hero, a, b) = three();
    deselect(&mut w, hero);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![a], a),
        "the hero deselected"
    );
    call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![b], b),
        "made uncontrollable"
    );

    let (mut w, hero) = hero_alone();
    deselect(&mut w, hero);
    assert_eq!(selection(&w), [hero], "alone in the party");
}

/// When the controlled creature leaves the active party, the party shall immediately make the whole selection the first
/// member left, living or not. [Remove 0x006377E0]
#[test]
fn the_controlled_creature_leaving_gives_control_to_the_first_member() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
    w.set_dead_for_test(hero, true);
    set_state(&mut w, a, AVAILABLE);
    assert_eq!((selection(&w), controlled(w.party_state())), (vec![hero], hero));
}

// The scripts' commands.

/// When a script runs SetControllable on a creature, the party shall immediately set its controllable flag, 1 for any
/// int not 0 and 0 for 0. [ForScript_SetControllable 0x006A5F40, SetControllable 0x00660FF0, 0x00661038]
#[test]
fn set_controllable_sets_the_flag_and_deselects_the_uncontrollable() {
    let (mut w, hero, a, _) = three();
    for v in [-1, 2, 1] {
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(controllable(&w, a), Some(0));
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(v)]);
        assert_eq!(controllable(&w, a), Some(1), "int {v}");
    }
    assert!(set_selection(&mut w, a, false));
    call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(1)]);
    assert_eq!(selection(&w), [a], "made controllable: the selection stays");
    let door = w.add(ObjectType::Placeable, "door", "", w.module(), Vec3::ZERO);
    for o in [door, OBJECT_INVALID] {
        call(&mut w, hero, SET_CONTROLLABLE, &[O(o), I(0)]);
    }
    assert!(w.creature(door).is_none_or(|c| c.control.controllable), "no creature");
}

/// When a script makes a creature uncontrollable, the party shall immediately deselect it, selecting the first living
/// controllable member with the Click if nobody was ever controlled. [SetControllable 0x00661038,
/// SelectFirstControllable 0x00636C00]
#[test]
fn an_uncontrollable_creature_is_deselected() {
    // (case, the member made uncontrollable as an index of [hero, m0, m1], one made dead first; who is selected)
    let cases: [(&str, usize, Option<usize>, usize); 3] = [
        ("the first in the party's order", 2, None, 0),
        ("the first passed over, uncontrollable", 0, None, 1),
        ("the first passed over, dead", 2, Some(0), 1),
    ];
    for (case, made, dead, chosen) in cases {
        let (mut w, m) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        let all = [hero, m[0], m[1]];
        if let Some(d) = dead {
            set_health(&mut w, all[d], 0.0);
        }
        nobody_ever_controlled(&mut w);
        told(&mut w);
        clicks(&mut w);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(all[made]), I(0)]);
        assert_eq!(
            (selection(&w), controlled(w.party_state())),
            (vec![all[chosen]], all[chosen]),
            "{case}"
        );
        assert!(told(&mut w), "{case}");
        assert_eq!(clicks(&mut w), 1, "{case}");
    }

    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    nobody_ever_controlled(&mut w);
    told(&mut w);
    w.party_state_mut().catch_up.insert(hero, 1.0);
    clicks(&mut w);
    call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
    assert!(w.party_state().selection.ids().is_empty(), "no member to take it");
    assert!(!told(&mut w));
    assert!(w.party_state().catch_up.contains_key(&hero));
    assert_eq!(clicks(&mut w), 0);
}

/// When a script runs SetPrimaryControlled on a creature, the party shall immediately make it controllable and, if
/// alive, the whole selection, without the Click or ON_SELECT. [SetPrimaryControlled 0x00661050: 0x00661074,
/// 0x00661096, 0x006610B2-0x006610C2]
#[test]
fn set_primary_controlled_selects_a_living_creature_quietly() {
    let (mut w, m) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    for &o in &m {
        call(&mut w, hero, SET_CONTROLLABLE, &[O(o), I(0)]);
    }
    set_health(&mut w, m[1], 0.0);
    quiet(&mut w);
    clicks(&mut w);
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(m[0])]);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![m[0]], m[0]),
        "alive"
    );
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(m[1])]);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![m[0]], m[0]),
        "dead: not selected"
    );
    assert_eq!(
        (controllable(&w, m[0]), controllable(&w, m[1])),
        (Some(1), Some(1)),
        "both made controllable"
    );
    assert_eq!(clicks(&mut w), 0);
    assert!(on_selects(&w).is_empty());
}

/// If there is no party, then SetPrimaryControlled shall immediately change neither the flag nor the selection.
/// [SetPrimaryControlled 0x00661074]
#[test]
fn without_a_party_set_primary_controlled_changes_nothing() {
    let (mut w, m) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    call(&mut w, hero, SET_CONTROLLABLE, &[O(m[0]), I(0)]);
    let before = selection(&w);
    let party = w.party();
    w.destroy(party);
    assert_eq!(get_party(&w), None);
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(m[0])]);
    assert_eq!((controllable(&w, m[0]), selection(&w)), (Some(0), before), "no party");
}

/// When a script runs SetControllable or SetPrimaryControlled, the command shall immediately pop the object, then
/// SetControllable's int, and push nothing. [SetControllable 0x00660FFD-0x00661048, SetPrimaryControlled
/// 0x0066105B-0x006610C8]
#[test]
fn the_control_commands_pop_their_arguments_and_push_nothing() {
    let (mut w, m) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    let c = m[0];
    let door = w.add(ObjectType::Placeable, "door", "", w.module(), Vec3::ZERO);
    // (case, command, the stack, its last cell on top; args)
    let succeeding: [(&str, u16, Vec<Value>, u8); 5] = [
        ("SetControllable, a creature", SET_CONTROLLABLE, vec![I(1), O(c)], 2),
        ("SetControllable, a placeable", SET_CONTROLLABLE, vec![I(1), O(door)], 2),
        (
            "SetControllable, no object",
            SET_CONTROLLABLE,
            vec![I(1), O(OBJECT_INVALID)],
            2,
        ),
        ("SetPrimaryControlled, a member", SET_PRIMARY_CONTROLLED, vec![O(c)], 1),
        (
            "SetPrimaryControlled, the hero",
            SET_PRIMARY_CONTROLLED,
            vec![O(hero)],
            1,
        ),
    ];
    for (case, command, stack, args) in succeeding {
        assert_eq!(run_on(&mut w, command, &stack, args), (Ok(()), vec![]), "{case}");
    }
    set_health(&mut w, c, 0.0);
    assert_eq!(
        run_on(&mut w, SET_PRIMARY_CONTROLLED, &[O(c)], 1),
        (Ok(()), vec![]),
        "dead"
    );
}

/// If a control command's pop finds no cell or a cell of another type, then the command shall immediately fail with an
/// error and change no flag and no selection. [SetControllable 0x00660FFD-0x00661048, SetPrimaryControlled
/// 0x0066105B-0x006610C8]
#[test]
fn a_control_commands_failed_pop_is_an_error() {
    let (mut w, m) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
    let hero = w.hero();
    let c = m[0];
    let before = controllable(&w, c);
    // (case, command, the stack, its last cell on top; args)
    let failing: [(&str, u16, Vec<Value>, u8); 5] = [
        ("SetControllable, an empty stack", SET_CONTROLLABLE, vec![], 2),
        ("SetControllable, the int missing", SET_CONTROLLABLE, vec![O(c)], 2),
        (
            "SetControllable, an int for the object",
            SET_CONTROLLABLE,
            vec![O(c), I(0)],
            2,
        ),
        (
            "SetPrimaryControlled, an empty stack",
            SET_PRIMARY_CONTROLLED,
            vec![],
            1,
        ),
        (
            "SetPrimaryControlled, an int for the object",
            SET_PRIMARY_CONTROLLED,
            vec![I(c as i32)],
            1,
        ),
    ];
    for (case, command, stack, args) in failing {
        assert!(run_on(&mut w, command, &stack, args).0.is_err(), "{case}");
    }
    assert_eq!(
        (controllable(&w, c), controlled(w.party_state())),
        (before, hero),
        "a failed pop changes nothing"
    );
}

// The box, select all, the load's restore.

/// When the player releases a box over creatures, the party shall immediately append each id once in the box's order,
/// the old selection dropped when asked, and tell the interface. [SetSelection(list) 0x00635630: 0x0063563C,
/// 0x00635668-0x006356FC, 0x006356A7-0x006356CA, 0x0063572B, 0x0063583A-0x0063584D]
#[test]
fn a_box_select_appends_each_creature_once_or_changes_nothing() {
    let (mut w, hero, a, b) = party_of_three();
    // (case, ids, clear first; answer, selection after)
    let steps = [
        ("each once in order", vec![b, a, b, a], true, true, vec![b, a]),
        ("an id of no creature", vec![hero, GONE], true, false, vec![b, a]),
        (
            "an id of no creature, kept",
            vec![hero, b, GONE],
            false,
            false,
            vec![b, a],
        ),
        ("empty", vec![], true, false, vec![b, a]),
        ("empty, kept", vec![], false, false, vec![b, a]),
        ("replaced", vec![a], true, true, vec![a]),
        (
            "appended after those kept",
            vec![b, a, hero],
            false,
            true,
            vec![a, b, hero],
        ),
        ("adding nothing", vec![hero, b], false, true, vec![a, b, hero]),
    ];
    for (case, ids, clear_first, answer, after) in steps {
        told(&mut w);
        assert_eq!(set_selection_list(&mut w, &ids, clear_first), answer, "{case}");
        assert_eq!(told(&mut w), answer, "{case}: told");
        assert_eq!(
            (controlled(w.party_state()), selection(&w)),
            (after[0], after),
            "{case}"
        );
    }
}

/// When the player asks to select the whole party, the party shall immediately select its first alone if every living
/// member is selected, else append each controllable living member not selected. [ToggleFullPartySelectMessage
/// 0x00636E40: 0x00636ECB, 0x00636ED3, 0x00636F0D, 0x00636F39; SelectAllControllable 0x00635860]
#[test]
fn select_all_toggles_between_the_party_and_its_first() {
    // (case, the selection before as indices of [hero, m0, m1], m0 dead, m1 uncontrollable; the selection after)
    type Case = (&'static str, &'static [usize], bool, bool, &'static [usize]);
    let cases: [Case; 4] = [
        ("all living selected: back to the first", &[2, 0, 1], false, false, &[2]),
        ("fewer: the rest appended in order", &[2], false, false, &[2, 0, 1]),
        ("a dead member selected besides", &[0, 1, 2], true, false, &[0, 1, 2]),
        (
            "a living uncontrollable member counted, not appended",
            &[0, 1],
            false,
            true,
            &[0, 1],
        ),
    ];
    for (case, before, dead, uncontrollable, after) in cases {
        let (mut w, m) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let all = [w.hero(), m[0], m[1]];
        if dead {
            set_health(&mut w, m[0], 0.0);
        }
        if uncontrollable {
            w.creature_data_mut(m[1]).control.controllable = false;
        }
        let ids: Vec<u32> = before.iter().map(|&i| all[i]).collect();
        assert!(set_selection_list(&mut w, &ids, true));
        clicks(&mut w);
        select_all(&mut w);
        let after: Vec<u32> = after.iter().map(|&i| all[i]).collect();
        assert_eq!(
            (controlled(w.party_state()), selection(&w)),
            (after[0], after),
            "{case}"
        );
        assert_eq!(clicks(&mut w), 0, "{case}");
    }

    let (mut w, hero, a, b) = party_of_three();
    w.creature_data_mut(a).control.controllable = false;
    for _ in 0..2 {
        select_all_controllable(&mut w);
        assert_eq!(selection(&w), [hero, b], "the uncontrollable and the selected skipped");
    }

    let (mut w, _) = party_of(0, Vec3::ZERO);
    let hero = w.hero();
    set_health(&mut w, hero, 0.0);
    set_selection(&mut w, OBJECT_INVALID, false);
    told(&mut w);
    select_all(&mut w);
    assert!(
        selection(&w).is_empty() && !told(&mut w),
        "nobody selected and nobody living"
    );
}

/// When a load restores the selection, the party shall immediately make the saved id the whole selection, without the
/// Click; a saved -1 shall change nothing. [RestoreSelection 0x00638560: 0x00638566, 0x0063856D, 0x00638570]
#[test]
fn a_load_restores_the_saved_selection() {
    let (mut w, hero, a, _) = three();
    assert!(set_selection_list(&mut w, &[a, hero], true));
    let serial = w.party_state().selection.serial();
    restore_selected(&mut w, OBJECT_INVALID, hero);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![a, hero], a),
        "a saved -1"
    );
    assert_eq!(w.party_state().selection.serial(), serial, "a saved -1");
    let s = stranger(&mut w, "s");
    clicks(&mut w);
    restore_selected(&mut w, s, hero);
    assert_eq!(
        (selection(&w), controlled(w.party_state())),
        (vec![s], s),
        "a creature outside the party"
    );
    assert_eq!(clicks(&mut w), 0);
    let serial = w.party_state().selection.serial();
    restore_selected(&mut w, s, hero);
    assert_eq!(w.party_state().selection.serial(), serial, "already the selection");
}

/// When a new game's hero joins, the party shall immediately make the hero the leader and the whole selection.
/// [CreateHeroFromChargen's join, Add 0x0063769E]
#[test]
fn a_new_games_hero_leads_and_is_selected() {
    let (mut w, hero) = hero_alone();
    w.create_party();
    assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), OBJECT_INVALID);
    join_new_game(&mut w);
    assert_eq!(
        (selection(&w), controlled(w.party_state()), leader(w.party_state())),
        (vec![hero], hero, hero),
        "a new game"
    );
}

// The leader.

/// When a script runs SetPartyLeader on a creature, the party shall immediately make it the leader and move it to the
/// head of the active party, the selection unchanged. [ForScript_SetPartyLeader 0x00636180]
#[test]
fn set_party_leader_moves_the_leader_first_and_leaves_control() {
    let (mut w, hero, a, b) = three();
    call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
    assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), b);
    assert_eq!(members(&w), [b, hero, a]);
    assert_eq!(controlled(w.party_state()), hero);
}

/// When control switches to another creature, the party shall never change the leader. [SetSelection 0x006368F0]
#[test]
fn a_switch_of_control_never_changes_the_leader() {
    let (mut w, hero, a, b) = three();
    call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
    // (case, the creature made the selection)
    for (case, o) in [
        ("a member", a),
        ("the hero", hero),
        ("the leader", b),
        ("none", OBJECT_INVALID),
    ] {
        set_selection(&mut w, o, false);
        assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), b, "{case}");
    }
}

// The bar the interface reads.

/// Whenever the active party changes, the party bar shall immediately hold its first four non-summoned members in
/// order, each with its summon or OBJECT_INVALID. [RebuildBar 0x00635B60: 0x00635CB7, 0x00635CF9, 0x00635D39,
/// 0x00635DAC, 0x00635C27, 0x00635F2E]
#[test]
fn the_bar_holds_the_first_four_members_and_their_summons() {
    let (w, m) = party_of(5, Vec3::new(0.0, -3.0, 0.0));
    assert_eq!(
        party_bar(&w).members,
        [w.hero(), m[0], m[1], m[2]],
        "the first four of six"
    );

    let (mut w, m) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
    let hero = w.hero();
    assert_eq!(party_bar(&w).members, [hero, m[0], m[1]], "the party's order");
    set_leader(&mut w, m[1]);
    assert_eq!(party_bar(&w).members, [m[1], hero, m[0]], "the leader first");
    set_health(&mut w, m[0], 0.0);
    assert_eq!(
        party_bar(&w).members,
        [m[1], hero, m[0]],
        "a dead member keeps its slot"
    );

    let (mut w, m) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
    let hero = w.hero();
    assert!(w.destroy(m[0]).is_some());
    assert_eq!(party_bar(&w).members, [hero, m[1], m[2], m[3]], "a member destroyed");

    let (mut w, m) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
    let hero = w.hero();
    let summoned_key = "creature.summon_link.is_summoned";
    w.set_object_field(m[0], summoned_key, crate::world::state::record::Value::Int(1));
    assert_eq!(party_bar(&w).members, [hero, m[1], m[2], m[3]], "a summoned member");
    w.set_object_field(m[0], summoned_key, crate::world::state::record::Value::Int(0));
    assert_eq!(
        party_bar(&w).members,
        [hero, m[0], m[1], m[2]],
        "the summoned byte cleared"
    );

    let (mut w, m) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let pet = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let key = "creature.summon_link.summoned_creature";
    w.set_object_field(m[0], key, crate::world::state::record::Value::Int(pet as i32));
    w.set_object_field(m[1], key, crate::world::state::record::Value::Int(-1));
    let bar = party_bar(&w);
    assert_eq!(bar.summons, [OBJECT_INVALID, pet, OBJECT_INVALID]);
    assert_eq!(
        bar.summon_slots(),
        [OBJECT_INVALID, pet, OBJECT_INVALID, OBJECT_INVALID]
    );

    let (mut w, _) = party_of(0, Vec3::new(0.0, -3.0, 0.0));
    w.create_party();
    assert_eq!(party_bar(&w), PartyBar::default(), "an empty party");
}

/// Whenever the active party or the selection changes, the bar shall immediately count its pickable living members and
/// its selected slots and summons. [RebuildBar 0x00635B60: 0x00635D09, 0x00635D1D, 0x00635D28, 0x00635E17, 0x00635E62,
/// 0x00635EDF-0x00635EE6; IsPickable 0x006BA810; OnSelectionChanged 0x006373B5]
#[test]
fn the_bar_counts_its_living_and_selected_members() {
    let counts = |w: &World| (party_bar(w).selectable, party_bar(w).selected);
    let (mut w, m) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
    let hero = w.hero();
    assert_eq!(counts(&w), (4, 1), "four walked, the hero selected");
    set_health(&mut w, m[0], 0.0);
    assert!(set_selection_list(&mut w, &[hero, m[3]], true));
    assert_eq!(counts(&w), (3, 1), "a dead member; the member off the bar selected");
    set_selection(&mut w, OBJECT_INVALID, false);
    assert_eq!(counts(&w).1, 0, "nothing selected");
    assert!(set_selection_list(&mut w, &[m[2], hero, m[0]], true));
    assert_eq!(counts(&w).1, 3, "each selected slot once");

    let (mut w, m) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
    w.creature_data_mut(m[0]).concealment.stealth_mode = 1;
    w.standing_mut(m[0]).unwrap().interaction.interactive = false;
    assert_eq!(counts(&w).0, 2, "a stealthed member is pickable");

    let (mut w, m) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
    w.creature_data_mut(m[0]).summon_link.is_summoned = true;
    assert!(set_selection_list(&mut w, &[m[0]], true));
    assert_eq!(counts(&w), (5, 0), "a summoned member counted selectable, no slot's");

    let (mut w, m) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let pet = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    assert!(set_selection_list(&mut w, &[pet], true));
    assert_eq!(counts(&w).1, 0, "a summon no slot carries");
    let key = "creature.summon_link.summoned_creature";
    w.set_object_field(m[0], key, crate::world::state::record::Value::Int(pet as i32));
    assert_eq!(counts(&w).1, 1, "a slot's summon");
    assert!(set_selection_list(&mut w, &[m[0], pet], true));
    assert_eq!(counts(&w).1, 2, "a slot and its summon");
    assert!(set_selection_list(&mut w, &[hero, m[0], pet], true));
    assert_eq!(counts(&w).1, 3, "each slot, its summon");
}

// The purse, the rooms, the entry.

/// When a purse is written, the interface's next update shall queue PARTY_MONEY_CHANGED (99) to the module with the
/// money, once however many members share it. [UpdateMemberGuiStats 0x0062FD60: 0x0062FE98, 0x0062FEBB, 0x0062FF57]
#[test]
fn a_purse_written_is_told_at_the_next_update() {
    let (mut w, m) = party_of(2, Vec3::ZERO);
    assert_eq!(m.len(), 2);
    let module = w.module();
    let party = w.party();
    let update = |w: &mut World| crate::gui::quickbar::update_quickbars(&mut crate::scripting::delivery::functions(w));
    // The joins wrote the purse: the first update tells of that.
    update(&mut w);
    seen(&mut w);
    let told = Seen::Queued {
        to: module,
        kind: PARTY_MONEY_CHANGED,
        creator: module,
        ints: vec![0],
    };
    for case in ["a new value", "the same value"] {
        let trace = Trace::run(&mut w, seen, |w| w.set_money(party, 0), 2, update);
        trace.at_next_update(&told);
        assert_eq!(trace.count(&told), 1, "{case}: once");
    }
    let trace = Trace::run(&mut w, seen, |_| {}, 1, update);
    trace.never(&told);
}

/// When the purse's event is queued, it shall name no target, and the module shall be the entry's caller and its
/// addressee. [UpdateMemberGuiStats 0x0062FD60: the creator at 0x0062FF2D, no +0x28 written; AddEventDeltaTime(0, 0,
/// module, module, 10) at 0x0062FF57]
#[test]
fn the_purses_event_names_no_target_and_is_queued_by_the_module() {
    let (mut w, _) = party_of(2, Vec3::ZERO);
    let module = w.module();
    let hero = w.hero();
    w.truncate_queue(0);
    crate::game::party::member_gui_stats::announce_money(&mut w, hero);
    let entries: Vec<_> = w
        .write_event_queue()
        .iter()
        .filter_map(|e| e.data.map(|q| (e.caller, e.target, q.event.kind, q.event.target)))
        .collect();
    assert_eq!(
        entries,
        [(
            module,
            module,
            PARTY_MONEY_CHANGED,
            crate::scripting::value::OBJECT_INVALID
        )]
    );
}

/// When an object is asked to be in an active member's room, the party shall immediately answer whether any of its
/// rooms (a placeable's two) is a member's, -1 being none. [IsObjectInMemberRoom 0x00637460, GatherMemberRooms
/// 0x00635FD0, AsPlaceable slot 0x24]
#[test]
fn an_object_is_in_a_members_room_by_its_rooms() {
    struct Rooms(Vec<(u32, Vec<i32>)>);
    impl crate::world::game::Data for Rooms {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn object_rooms(&self, _: &World, o: u32) -> Vec<i32> {
            self.0
                .iter()
                .find(|r| r.0 == o)
                .map(|r| r.1.clone())
                .unwrap_or_default()
        }
    }
    let (w, hero, a, b) = party_of_three();
    let (creature, placeable) = (900, 901);
    // (case, the rooms the host gives, the object, in)
    let cases = [
        (
            "a creature by another room",
            vec![(hero, vec![1]), (a, vec![2]), (b, vec![-1]), (creature, vec![9])],
            creature,
            false,
        ),
        (
            "a placeable by its second room",
            vec![(hero, vec![1]), (a, vec![2]), (placeable, vec![9, 5, 2])],
            placeable,
            true,
        ),
        (
            "a placeable by its first room",
            vec![(hero, vec![1]), (a, vec![2]), (placeable, vec![9, 1, 5])],
            placeable,
            true,
        ),
        (
            "a creature by its own room",
            vec![(hero, vec![1]), (a, vec![2]), (creature, vec![2])],
            creature,
            true,
        ),
        (
            "room -1 is none",
            vec![(hero, vec![1]), (b, vec![-1]), (creature, vec![-1])],
            creature,
            false,
        ),
    ];
    for (case, rooms, o, inside) in cases {
        assert_eq!(is_object_in_member_room(&w, &Rooms(rooms), o), inside, "{case}");
    }
}

/// When the player's creature enters the module, the player shall immediately queue ENTER to the module, and if there
/// is no module, shall raise nothing, not even a dead entrant's DEATH. [CCPlayer::RaiseEntryEvents 0x0069DAA7,
/// 0x0069DABD, 0x0069DB27]
#[test]
fn entering_raises_the_modules_events_only_with_a_module() {
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    set_health(&mut w, hero, 0.0);
    let module = w.module();
    crate::game::party::player::raise_entry_events(&mut w, hero);
    assert!(w.next_given_to().is_some(), "with the module: ENTER");
    while w.next_given_to().is_some() {}
    w.destroy(module);
    crate::game::party::player::raise_entry_events(&mut w, hero);
    assert!(w.next_given_to().is_none(), "no module, no DEATH");
}

/// When a saved game's load places the party, the loading mode shall select the saved creature after the placement,
/// the area's ENTER coming from whoever the joins left controlled. [PlaceParty 0x006C73C0, then
/// CCParty::RestoreSelection 0x00638560]
#[test]
fn the_saved_selection_is_applied_after_the_party_is_placed() {
    let mut other = OBJECT_INVALID;
    let (mut w, area) = loaded(&[], |w, area| {
        other = standing(w, area, 5.0);
        set_follower_state(w, other, ACTIVE);
        other
    });
    let hero = w.hero();
    let mut at_arrival = OBJECT_INVALID;
    w.place_party_after_load(area, |w| at_arrival = controlled(w.party_state()));
    assert_eq!(at_arrival, hero, "the placement sees the joins' selection");
    assert_eq!(controlled(w.party_state()), other, "then the saved one");
}
