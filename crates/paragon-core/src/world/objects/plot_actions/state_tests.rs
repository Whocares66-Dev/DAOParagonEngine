use super::test_support::{Defines, army, run_action, three, with_states};
use crate::scripting::value::Value::{self, Float as F, Int as I};
use crate::world::objects::plot_actions::{ARMY_INFO_DEFAULT_COUNT, PLOT_ACTION_SLOTS, PlotActions};
/// 0x006FDB59: the set given is the current one, 0 too.
#[test]
fn set_plot_action_set_0x006fdb40_stores_the_set() {
    let mut a = with_states(&[]);
    a.set_set(7);
    assert_eq!(a.set, 7);
    a.set_set(0);
    assert_eq!(a.set, 0);
}

/// 0x006FDB73-0x006FDB7E: set 0 empties the list and leaves NewActionSet as it was.
#[test]
fn set_plot_action_set_0x006fdb40_set_0_empties_the_list() {
    let mut a = with_states(&[(1, 1)]);
    a.set_set(1);
    assert!(!a.shown.is_empty());
    a.set_set(0);
    assert!(a.shown.is_empty());
    assert!(a.new_set, "left at 1");
    a.new_set = false;
    a.set_set(0);
    assert!(!a.new_set, "left at 0");
}

/// 0x006FDB91-0x006FDB93: any other set makes NewActionSet 1, a set with no actions too.
#[test]
fn set_plot_action_set_0x006fdb40_another_set_is_new() {
    let mut a = with_states(&[]);
    a.set_set(9);
    assert!(a.new_set);
}

/// 0x006FDBA9: the old list is cleared first; a slot shown before that does not qualify now is gone.
#[test]
fn set_plot_action_set_0x006fdb40_clears_the_old_list() {
    let mut a = with_states(&[(1, 1), (5, 1)]);
    a.set_set(1);
    a.set_state(5, 0);
    a.set_state(6, 1);
    assert_eq!(a.shown, [1, 6, 0, 0, 0], "set 2's action taken into an empty slot");
    a.set_set(1);
    assert_eq!(a.shown, [1, 0, 0, 0, 0]);
}

/// 0x006FDBF3 and 0x006FDC18: an action of the set whose state is not 0 is listed, any state.
#[test]
fn set_plot_action_set_0x006fdb40_lists_the_sets_actions_with_a_state() {
    let mut a = with_states(&[(1, 1), (2, 2), (3, -1)]);
    a.set_set(1);
    assert_eq!(a.shown, [1, 2, 3, 0, 0]);
}

/// Left out: another set's action whatever its state, and the set's own with state 0.
#[test]
fn set_plot_action_set_0x006fdb40_leaves_out_other_sets_and_state_0() {
    let mut a = with_states(&[(1, 0), (2, 1), (5, 1), (6, 3)]);
    a.set_set(1);
    assert_eq!(a.shown, [2, 0, 0, 0, 0]);
    a.set_set(2);
    assert_eq!(a.shown, [5, 6, 0, 0, 0]);
}

/// 0x006FDBB0-0x006FDC53: in the action table's order, not by id or by state.
#[test]
fn set_plot_action_set_0x006fdb40_keeps_the_tables_order() {
    let mut a = PlotActions::default();
    a.load_table([(4, 1), (2, 1), (3, 1)]);
    for id in [3, 2, 4] {
        a.read_from_save(id, 1, 0, None);
    }
    a.set_set(1);
    assert_eq!(a.shown, [4, 2, 3, 0, 0]);
}

/// 0x006FDC70-0x006FDCD0: a short list is padded with empty slots to five, an empty one too.
#[test]
fn set_plot_action_set_0x006fdb40_pads_to_five() {
    let mut a = with_states(&[(1, 1)]);
    a.set_set(1);
    assert_eq!(a.shown.len(), PLOT_ACTION_SLOTS);
    assert_eq!(a.shown, [1, 0, 0, 0, 0]);
    a.set_set(3);
    assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS]);
}

/// 0x006FDC6B-0x006FDC6E: five or more are neither padded nor cut.
#[test]
fn set_plot_action_set_0x006fdb40_five_or_more_are_kept_whole() {
    let mut a = PlotActions::default();
    a.load_table((1..=7).map(|id| (id, 1)));
    for id in 1..=7 {
        a.read_from_save(id, 1, 0, None);
    }
    a.set_set(1);
    assert_eq!(a.shown, [1, 2, 3, 4, 5, 6, 7]);
    let mut b = PlotActions::default();
    b.load_table((1..=5).map(|id| (id, 1)));
    for id in 1..=5 {
        b.read_from_save(id, 1, 0, None);
    }
    b.set_set(1);
    assert_eq!(b.shown, [1, 2, 3, 4, 5]);
}

/// The script command (`SETPLOTACTIONSET` 0x006658E0) loads the table first, so a set chosen before any other
/// plot-action command lists the table's actions.
#[test]
fn set_plot_action_set_0x006fdb40_the_script_command_lists_the_loaded_table() {
    let (mut w, _, _) = army();
    w.plots_mut().actions = PlotActions::default();
    w.plots_mut().actions.read_from_save(4, 1, 0, None);
    let defines = Defines(vec![(Some(4), Some(2)), (Some(8), Some(2))]);
    let (ok, _) = run_action(
        &mut w,
        crate::scripting::commands::names::SET_PLOT_ACTION_SET,
        1,
        &[I(2)],
        Some(&defines),
    );
    assert!(ok);
    assert_eq!(w.plots().actions.shown, [4, 0, 0, 0, 0]);
    assert!(w.plots().actions.new_set);
}

/// `SETPLOTACTIONSET` (0x006658E0): one integer popped (0x006658EB) and nothing pushed (0x0066591B), the stack
/// below kept; a non-integer on top fails the call (0xFFFFFD81 at 0x006658F4) and the set is left as it was.
#[test]
fn set_plot_action_set_0x006658e0_pops_one_int_and_pushes_nothing() {
    let defines = Defines(vec![(Some(4), Some(2))]);
    let run = |w: &mut crate::world::World, top: Value| {
        run_action(
            w,
            crate::scripting::commands::names::SET_PLOT_ACTION_SET,
            1,
            &[I(9), top],
            Some(&defines),
        )
    };
    let (mut w, _, _) = army();
    w.plots_mut().actions = PlotActions::default();
    let (ok, stack) = run(&mut w, I(2));
    assert!(ok);
    assert_eq!(stack, [I(9)]);
    assert_eq!(w.plots().actions.set, 2);
    let (ok, _) = run(&mut w, F(3.0));
    assert!(!ok);
    assert_eq!(w.plots().actions.set, 2);
}

/// `SETPLOTACTIONSENABLED` (0x00665930) over `w` with 9 under `top`.
fn run_set_plot_actions_enabled(w: &mut crate::world::World, top: Value) -> (bool, Vec<Value>) {
    run_action(
        w,
        crate::scripting::commands::names::SET_PLOT_ACTIONS_ENABLED,
        1,
        &[I(9), top],
        None,
    )
}

/// `SETPLOTACTIONSTATE` (0x00665980) over `w` with `pushed` on the stack.
fn run_set_plot_action_state(w: &mut crate::world::World, pushed: &[Value]) -> (bool, Vec<Value>) {
    run_action(
        w,
        crate::scripting::commands::names::SET_PLOT_ACTION_STATE,
        2,
        pushed,
        None,
    )
}

/// `SETPLOTACTIONCOUNT` (0x00665A50) over `w` with `pushed` on the stack.
fn run_set_plot_action_count(w: &mut crate::world::World, pushed: &[Value]) -> (bool, Vec<Value>) {
    run_action(
        w,
        crate::scripting::commands::names::SET_PLOT_ACTION_COUNT,
        2,
        pushed,
        None,
    )
}

/// `GETPLOTACTIONCOUNT` (0x00665AB0) over `w` with `pushed` on the stack and `data` the host's tables.
fn run_get_plot_action_count(
    w: &mut crate::world::World,
    pushed: &[Value],
    data: Option<&Defines>,
) -> (bool, Vec<Value>) {
    let data = data.map(|d| d as &dyn crate::world::game::Data);
    run_action(
        w,
        crate::scripting::commands::names::GET_PLOT_ACTION_COUNT,
        1,
        pushed,
        data,
    )
}

/// `GETPLOTACTIONSTATE` (0x006659E0) over `w` with `pushed` on the stack and `data` the host's tables.
fn run_get_plot_action_state(
    w: &mut crate::world::World,
    pushed: &[Value],
    data: Option<&Defines>,
) -> (bool, Vec<Value>) {
    let data = data.map(|d| d as &dyn crate::world::game::Data);
    run_action(
        w,
        crate::scripting::commands::names::GET_PLOT_ACTION_STATE,
        1,
        pushed,
        data,
    )
}

/// 0x00665966 `SETNZ DL`, stored as the byte at 0x006FC462: any non-zero int is Enabled.
#[test]
fn set_plot_actions_enabled_0x00665930_any_non_zero_enables() {
    for v in [1, -1, 7] {
        let (mut w, _, _) = army();
        w.plots_mut().actions.enabled = false;
        let (ok, _) = run_set_plot_actions_enabled(&mut w, I(v));
        assert!(ok);
        assert!(w.plots().actions.enabled, "{v}");
    }
}

/// 0 disables the control; a later non-zero call enables it again.
#[test]
fn set_plot_actions_enabled_0x00665930_zero_disables_and_back() {
    let (mut w, _, _) = army();
    assert!(w.plots().actions.enabled, "on until a script says otherwise");
    run_set_plot_actions_enabled(&mut w, I(0));
    assert!(!w.plots().actions.enabled);
    run_set_plot_actions_enabled(&mut w, I(1));
    assert!(w.plots().actions.enabled);
}

/// One integer popped (0x0066593B) and nothing pushed (`RET 0x8` at 0x00665972 with 0): the value below is kept.
#[test]
fn set_plot_actions_enabled_0x00665930_pops_one_int_and_pushes_nothing() {
    let (mut w, _, _) = army();
    let (ok, stack) = run_set_plot_actions_enabled(&mut w, I(0));
    assert!(ok);
    assert_eq!(stack, [I(9)]);
}

/// A non-integer on top fails the call (0xFFFFFD81 at 0x00665944) before anything is stored.
#[test]
fn set_plot_actions_enabled_0x00665930_non_int_fails_and_keeps_enabled() {
    let (mut w, _, _) = army();
    let (ok, _) = run_set_plot_actions_enabled(&mut w, F(0.0));
    assert!(!ok);
    assert!(w.plots().actions.enabled);
}

/// ForScript_SetPlotActionsEnabled (0x006FC450) writes the one byte: the set, the list, states, counts,
/// NewActionSet and the action table are as they were, disabled or not.
#[test]
fn set_plot_actions_enabled_0x00665930_touches_only_enabled() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.set_plot_action_count(1, 3);
    let before = w.plots().actions.clone();
    run_set_plot_actions_enabled(&mut w, I(0));
    let a = &w.plots().actions;
    assert_eq!(a.set, before.set);
    assert_eq!(a.shown, before.shown);
    assert_eq!(a.states, before.states);
    assert_eq!(a.counts, before.counts);
    assert_eq!(a.new_set, before.new_set);
    assert_eq!(a.table, before.table);
}

/// The attribute's notification (slot +0x24 at 0x006FC46B): the next reader sees the flag just set, so the army
/// bar's `ArmyControl.Enabled`, of a view made from the control after the call, answers 0 and then 1.
#[test]
fn set_plot_actions_enabled_0x006fc450_its_readers_see_the_flag_at_once() {
    use crate::gui::panels::army::{ArmyView, get};
    let enabled = |w: &crate::world::World| {
        let view = ArmyView {
            enabled: w.plots().actions.enabled,
            ..ArmyView::default()
        };
        get(Some(&view), "ArmyControl.Enabled").flatten()
    };
    let (mut w, _, _) = army();
    run_set_plot_actions_enabled(&mut w, I(0));
    assert_eq!(enabled(&w).as_deref(), Some("0"));
    run_set_plot_actions_enabled(&mut w, I(2));
    assert_eq!(enabled(&w).as_deref(), Some("1"));
}

/// The first int popped (0x0066598E) is the action, the second (0x006659AC) its state, handed on as (id, state)
/// (0x006659D1-0x006659D3): the state is the action's after.
#[test]
fn set_plot_action_state_0x00665980_pops_the_id_then_the_state() {
    let (mut w, _, _) = army();
    let (ok, _) = run_set_plot_action_state(&mut w, &[I(7), I(2)]);
    assert!(ok);
    assert_eq!(w.plots().actions.get_plot_action_state(2), 7);
    assert_eq!(w.plots().actions.get_plot_action_state(7), 0);
}

/// An id the list lacks is stored nowhere (`FindArmyInfoById` null in 0x006FD150).
#[test]
fn set_plot_action_state_0x00665980_an_unknown_action_is_left_alone() {
    let (mut w, _, _) = army();
    let before = w.plots().actions.clone();
    let (ok, _) = run_set_plot_action_state(&mut w, &[I(1), I(9)]);
    assert!(ok);
    assert_eq!(w.plots().actions.get_plot_action_state(9), 0);
    assert_eq!(w.plots().actions.states, before.states);
    assert_eq!(w.plots().actions.shown, before.shown);
}

/// Nothing pushed (`XOR EAX, EAX` at 0x006659D8): only the two ints are taken, the value below kept.
#[test]
fn set_plot_action_state_0x00665980_pushes_nothing() {
    let (mut w, _, _) = army();
    let (ok, stack) = run_set_plot_action_state(&mut w, &[I(9), I(1), I(2)]);
    assert!(ok);
    assert_eq!(stack, [I(9)]);
}

/// A non-int first (on top) fails the call (0xFFFFFD81 at 0x00665997) and sets nothing; a non-int state fails it
/// (the `JZ` at 0x006659B3) and the action's state is left.
#[test]
fn set_plot_action_state_0x00665980_a_non_int_argument_fails() {
    // (case, the stack)
    let cases = [("a non-int id", [I(1), F(2.0)]), ("a non-int state", [F(1.0), I(2)])];
    for (case, pushed) in cases {
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_state(&mut w, &pushed);
        assert!(!ok, "{case}");
        assert_eq!(w.plots().actions.get_plot_action_state(2), 0, "{case}");
        assert_eq!(w.plots().actions.shown, [1, 0, 0, 0, 0], "{case}");
    }
}

/// Through ForScript_SetPlotActionState (0x006FD150): 0 to 1 takes the first empty slot and flags Updated; back to
/// 0 empties the slot.
#[test]
fn set_plot_action_state_0x00665980_raises_and_hides_on_the_shown_list() {
    let (mut w, _, _) = army();
    run_set_plot_action_state(&mut w, &[I(1), I(2)]);
    assert_eq!(w.plots().actions.shown, [1, 2, 0, 0, 0]);
    assert!(w.plots().actions.updated.contains(&2));
    run_set_plot_action_state(&mut w, &[I(0), I(2)]);
    assert_eq!(w.plots().actions.shown, [1, 0, 0, 0, 0]);
}

/// The first int popped (0x00665A5E) is the action, the second (0x00665A7C) its count, handed on as (id, count)
/// (0x00665AA1-0x00665AA3): the count is the action's after, 0 and negatives too.
#[test]
fn set_plot_action_count_0x00665a50_pops_the_id_then_the_count() {
    for count in [4, 0, -2] {
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_count(&mut w, &[I(count), I(2)]);
        assert!(ok);
        assert_eq!(w.plots().actions.get_plot_action_count(2), count, "{count}");
    }
    let (mut w, _, _) = army();
    run_set_plot_action_count(&mut w, &[I(1), I(2)]);
    assert_eq!(
        w.plots().actions.get_plot_action_count(1),
        ARMY_INFO_DEFAULT_COUNT,
        "not the id 1"
    );
}

/// An id the list lacks stores nothing (`FindArmyInfoById` null in 0x006FD050): its count still answers 0.
#[test]
fn set_plot_action_count_0x00665a50_an_unknown_action_is_left_alone() {
    let (mut w, _, _) = army();
    let (ok, _) = run_set_plot_action_count(&mut w, &[I(5), I(9)]);
    assert!(ok);
    assert!(!w.plots().actions.counts.contains_key(&9));
    assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
}

/// Nothing pushed (`XOR EAX, EAX` at 0x00665AA8): only the two ints are taken, the value below kept.
#[test]
fn set_plot_action_count_0x00665a50_pushes_nothing() {
    let (mut w, _, _) = army();
    let (ok, stack) = run_set_plot_action_count(&mut w, &[I(9), I(3), I(2)]);
    assert!(ok);
    assert_eq!(stack, [I(9)]);
}

/// A non-int id (on top) fails the call (0xFFFFFD81 at 0x00665A67) and stores no count; a non-int count fails it
/// (the `JZ` at 0x00665A83) and the action's count is left.
#[test]
fn set_plot_action_count_0x00665a50_a_non_int_argument_fails() {
    // (case, the stack)
    let cases = [("a non-int id", [I(3), F(2.0)]), ("a non-int count", [F(3.0), I(2)])];
    for (case, pushed) in cases {
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_count(&mut w, &pushed);
        assert!(!ok, "{case}");
        assert_eq!(
            w.plots().actions.get_plot_action_count(2),
            ARMY_INFO_DEFAULT_COUNT,
            "{case}"
        );
    }
}

/// 0x006FD050 writes the count alone: the states, Updated, the shown list and the set are as they were.
#[test]
fn set_plot_action_count_0x00665a50_touches_only_the_count() {
    let (mut w, _, _) = army();
    let before = w.plots().actions.clone();
    run_set_plot_action_count(&mut w, &[I(6), I(1)]);
    let a = &w.plots().actions;
    assert_eq!(a.get_plot_action_count(1), 6);
    assert_eq!(a.states, before.states);
    assert_eq!(a.updated, before.updated);
    assert_eq!(a.shown, before.shown);
    assert_eq!(a.set, before.set);
}

/// 0x006FD06D: an action of the list takes the count as given, any int (no test between the lookup and the store),
/// and GetPlotActionCount answers it in place of the constructor's -1.
#[test]
fn set_plot_action_count_0x006fd050_stores_any_count_as_given() {
    for count in [3, 0, -1, -7, i32::MAX, i32::MIN] {
        let (mut w, _, _) = army();
        assert_eq!(w.plots().actions.get_plot_action_count(2), ARMY_INFO_DEFAULT_COUNT);
        w.plots_mut().actions.set_plot_action_count(2, count);
        assert_eq!(w.plots().actions.get_plot_action_count(2), count, "{count}");
    }
}

/// 0x006FD05C: `FindArmyInfoById` null jumps to the return, nothing stored; the id still answers 0.
#[test]
fn set_plot_action_count_0x006fd050_an_id_the_list_lacks_stores_nothing() {
    let (mut w, _, _) = army();
    let before = w.plots().actions.counts.clone();
    w.plots_mut().actions.set_plot_action_count(9, 4);
    w.plots_mut().actions.set_plot_action_count(0, 4);
    assert_eq!(w.plots().actions.counts, before);
    assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
    assert_eq!(w.plots().actions.get_plot_action_count(0), 0);
}

/// Only the found action's +0x7C is written: the other actions' counts, the states, Updated, the shown list, the
/// set and the cooldowns are as they were.
#[test]
fn set_plot_action_count_0x006fd050_writes_only_that_actions_count() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.set_plot_action_count(3, 8);
    let before = w.plots().actions.clone();
    w.plots_mut().actions.set_plot_action_count(1, 5);
    let a = &w.plots().actions;
    assert_eq!(a.get_plot_action_count(1), 5);
    assert_eq!(a.get_plot_action_count(3), 8);
    assert_eq!(a.get_plot_action_count(2), ARMY_INFO_DEFAULT_COUNT);
    assert_eq!(a.states, before.states);
    assert_eq!(a.updated, before.updated);
    assert_eq!(a.shown, before.shown);
    assert_eq!(a.set, before.set);
    assert_eq!(a.new_set, before.new_set);
    assert_eq!(a.cooldowns, before.cooldowns);
}

/// Each call overwrites the count: the last one set is read back.
#[test]
fn set_plot_action_count_0x006fd050_the_last_count_set_wins() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.set_plot_action_count(1, 4);
    w.plots_mut().actions.set_plot_action_count(1, -1);
    w.plots_mut().actions.set_plot_action_count(1, 2);
    assert_eq!(w.plots().actions.get_plot_action_count(1), 2);
}

/// The count follows the action whatever its state: one of state 0, off the shown list, is found by
/// `FindArmyInfoById` (0x006FCA50 reads the id alone) and takes the count.
#[test]
fn set_plot_action_count_0x006fd050_an_action_of_state_0_takes_it() {
    let (mut w, _, _) = army();
    assert_eq!(w.plots().actions.get_plot_action_state(2), 0);
    w.plots_mut().actions.set_plot_action_count(2, 6);
    assert_eq!(w.plots().actions.get_plot_action_count(2), 6);
}

/// 0x006FD094: an action of the list answers its +0x7C as stored, any int.
#[test]
fn get_plot_action_count_0x006fd080_answers_the_stored_count() {
    for count in [4, 0, -5, i32::MAX, i32::MIN] {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(1, count);
        assert_eq!(w.plots().actions.get_plot_action_count(1), count, "{count}");
    }
}

/// An action of the list no script gave a count answers the constructor's (0x006FCBD0) +0x7C.
#[test]
fn get_plot_action_count_0x006fd080_an_unset_action_answers_the_default() {
    let (w, _, _) = army();
    for id in [1, 2, 3] {
        assert_eq!(
            w.plots().actions.get_plot_action_count(id),
            ARMY_INFO_DEFAULT_COUNT,
            "{id}"
        );
    }
}

/// 0x006FD08F: `FindArmyInfoById` null returns the 0 of 0x006FD086, not the default -1, a count kept for the id or
/// not.
#[test]
fn get_plot_action_count_0x006fd080_an_id_the_list_lacks_answers_0() {
    let (mut w, _, _) = army();
    assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
    assert_eq!(w.plots().actions.get_plot_action_count(0), 0);
    w.plots_mut().actions.counts.insert(9, 4);
    assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
}

/// A count a save gave (`ArmyInfo::ReadFromSave` 0x006FD0B0 into +0x7C) is answered.
#[test]
fn get_plot_action_count_0x006fd080_answers_a_saved_count() {
    let (mut w, _, _) = army();
    w.plots_mut()
        .actions
        .army_control_read_from_save(&[[2, 1, 7, 0]], true, 1);
    assert_eq!(w.plots().actions.get_plot_action_count(2), 7);
}

/// The read changes nothing.
#[test]
fn get_plot_action_count_0x006fd080_only_reads() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.set_plot_action_count(1, 3);
    let before = w.plots().actions.clone();
    for id in [1, 2, 9] {
        w.plots().actions.get_plot_action_count(id);
    }
    let a = &w.plots().actions;
    assert_eq!(a.counts, before.counts);
    assert_eq!(a.states, before.states);
    assert_eq!(a.updated, before.updated);
    assert_eq!(a.shown, before.shown);
    assert_eq!(a.set, before.set);
}

/// One int popped (0x00665ABF), the action's count pushed (0x00665AFA) over the value below: what
/// SetPlotActionCount stored, 0 and negatives too.
#[test]
fn get_plot_action_count_0x00665ab0_pushes_the_stored_count() {
    for count in [5, 0, -3] {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(2, count);
        let (ok, stack) = run_get_plot_action_count(&mut w, &[I(9), I(2)], None);
        assert!(ok);
        assert_eq!(stack, [I(9), I(count)], "{count}");
    }
}

/// An action of the list no script gave a count answers the constructor's (0x006FCBD0), -1.
#[test]
fn get_plot_action_count_0x00665ab0_an_unset_action_answers_the_default() {
    let (mut w, _, _) = army();
    let (ok, stack) = run_get_plot_action_count(&mut w, &[I(2)], None);
    assert!(ok);
    assert_eq!(stack, [I(ARMY_INFO_DEFAULT_COUNT)]);
}

/// An id the list lacks answers 0 (`FindArmyInfoById` 0x006FCA50 null in 0x006FD080), a count stored for it or not.
#[test]
fn get_plot_action_count_0x00665ab0_an_unknown_action_answers_0() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.counts.insert(9, 4);
    let (ok, stack) = run_get_plot_action_count(&mut w, &[I(9)], None);
    assert!(ok);
    assert_eq!(stack, [I(0)]);
}

/// A non-int fails the call (0xFFFFFD81 at 0x00665AC8) and no count is pushed.
#[test]
fn get_plot_action_count_0x00665ab0_a_non_int_fails_and_pushes_nothing() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.set_plot_action_count(1, 6);
    let (ok, stack) = run_get_plot_action_count(&mut w, &[I(9), F(1.0)], None);
    assert!(!ok);
    assert!(!stack.contains(&I(6)));
    assert!(!stack.contains(&I(ARMY_INFO_DEFAULT_COUNT)));
}

/// The action list is plotactiondefines' ([`super::PLOT_ACTION_DEFINES`]): as the first plot-action command a script runs,
/// an action that table defines is found and its count answered.
#[test]
fn get_plot_action_count_0x00665ab0_reads_the_loaded_table() {
    let (mut w, _, _) = army();
    w.plots_mut().actions = PlotActions::default();
    w.plots_mut().actions.read_from_save(4, 1, 8, None);
    let defines = Defines(vec![(Some(4), Some(2))]);
    let (ok, stack) = run_get_plot_action_count(&mut w, &[I(4)], Some(&defines));
    assert!(ok);
    assert_eq!(stack, [I(8)]);
}

/// One int popped (0x006659EF), the action's state pushed (0x00665A2A) over the value below: what
/// SetPlotActionState stored, 0 and negatives too.
#[test]
fn get_plot_action_state_0x006659e0_pushes_the_stored_state() {
    for state in [1, 7, -3, 0] {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_state(2, state);
        let (ok, stack) = run_get_plot_action_state(&mut w, &[I(9), I(2)], None);
        assert!(ok);
        assert_eq!(stack, [I(9), I(state)], "{state}");
    }
}

/// An action of the list no script set answers the constructor's state, 0.
#[test]
fn get_plot_action_state_0x006659e0_an_unset_action_answers_0() {
    let (mut w, _, _) = army();
    let (ok, stack) = run_get_plot_action_state(&mut w, &[I(2)], None);
    assert!(ok);
    assert_eq!(stack, [I(0)]);
}

/// An id the list lacks answers 0 (`FindArmyInfoById` 0x006FCA50 null in 0x006FD020), a state stored for it or not.
#[test]
fn get_plot_action_state_0x006659e0_an_unknown_action_answers_0() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.states.insert(9, 4);
    let (ok, stack) = run_get_plot_action_state(&mut w, &[I(9)], None);
    assert!(ok);
    assert_eq!(stack, [I(0)]);
}

/// `ForScript_GetPlotActionState` (0x006FD020): an action of the list answers its state as last stored (+0x6C read
/// at 0x006FD034), the one SetPlotActionState set, every action by its own.
#[test]
fn for_script_get_plot_action_state_0x006fd020_answers_the_stored_state() {
    let mut a = PlotActions::default();
    a.load_table([(4, 1), (5, 1)]);
    a.set_state(4, 2);
    a.set_state(5, 7);
    a.set_state(4, 3);
    assert_eq!(a.get_plot_action_state(4), 3);
    assert_eq!(a.get_plot_action_state(5), 7);
    a.read_from_save(5, -6, 0, None);
    assert_eq!(a.get_plot_action_state(5), -6);
}

/// An action of the list never given a state answers `ArmyInfo::ArmyInfo`'s (0x006FCBD0), 0.
#[test]
fn for_script_get_plot_action_state_0x006fd020_an_unset_action_answers_0() {
    let mut a = PlotActions::default();
    a.load_table([(4, 1)]);
    assert_eq!(a.get_plot_action_state(4), 0);
}

/// An id `FindArmyInfoById` (0x006FCA50) does not find answers 0 (ESI zeroed at 0x006FD026, returned at
/// 0x006FD03D), a state stored for it all the same; an action with no ActionSet is not in the list (`load_table`).
#[test]
fn for_script_get_plot_action_state_0x006fd020_an_id_not_in_the_list_answers_0() {
    let mut a = PlotActions::default();
    a.load_table([(4, 1), (6, 0)]);
    a.states.insert(9, 5);
    a.states.insert(6, 5);
    assert_eq!(a.get_plot_action_state(9), 0);
    assert_eq!(a.get_plot_action_state(6), 0);
    let empty = PlotActions {
        states: [(4, 2)].into_iter().collect(),
        ..PlotActions::default()
    };
    assert_eq!(empty.get_plot_action_state(4), 0);
}

/// A non-int fails the call (0xFFFFFD81 at 0x006659F8) and nothing is pushed.
#[test]
fn get_plot_action_state_0x006659e0_a_non_int_fails_and_pushes_nothing() {
    let (mut w, _, _) = army();
    let (ok, stack) = run_get_plot_action_state(&mut w, &[I(9), F(1.0)], None);
    assert!(!ok);
    assert!(!stack.contains(&I(1)));
    assert!(stack.len() <= 2);
}

/// The action list is plotactiondefines' ([`super::PLOT_ACTION_DEFINES`]): as the first plot-action command a script runs,
/// an action that table defines is found and its state answered.
#[test]
fn get_plot_action_state_0x006659e0_reads_the_loaded_table() {
    let (mut w, _, _) = army();
    w.plots_mut().actions = PlotActions::default();
    w.plots_mut().actions.read_from_save(4, 3, 0, None);
    let defines = Defines(vec![(Some(4), Some(2))]);
    let (ok, stack) = run_get_plot_action_state(&mut w, &[I(4)], Some(&defines));
    assert!(ok);
    assert_eq!(stack, [I(3)]);
}

/// 0x006FD16A: an id the list lacks stores nothing and takes no slot.
#[test]
fn set_plot_action_state_0x006fd150_an_unknown_action_is_left_alone() {
    let mut a = three();
    a.set_state(9, 1);
    assert!(a.states.is_empty());
    assert_eq!(a.get_plot_action_state(9), 0);
    assert!(!a.updated.contains(&9));
    assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS]);
}

/// 0x006FD18A: the state is stored as given.
#[test]
fn set_plot_action_state_0x006fd150_stores_the_state() {
    let mut a = three();
    for state in [1, 7, -3, 0, 2] {
        a.set_state(1, state);
        assert_eq!(a.get_plot_action_state(1), state);
    }
}

/// 0x006FD195-0x006FD1B8: from 0 or 2 to 1 the action is flagged Updated.
#[test]
fn set_plot_action_state_0x006fd150_raised_to_1_from_0_or_2_is_updated() {
    let mut a = three();
    a.set_state(1, 1);
    assert!(a.updated.contains(&1), "from 0");
    a.set_state(2, 2);
    assert!(!a.updated.contains(&2));
    a.set_state(2, 1);
    assert!(a.updated.contains(&2), "from 2");
}

/// No other change flags it: 1 to 1, 3 to 1, 0 to 2 or 3.
#[test]
fn set_plot_action_state_0x006fd150_no_other_change_is_updated() {
    let mut a = three();
    a.set_state(1, 2);
    a.set_state(2, 3);
    assert!(a.updated.is_empty(), "0 to 2 or 3");
    a.set_state(2, 1);
    assert!(!a.updated.contains(&2), "3 to 1");
    a.set_state(3, 1);
    a.updated.clear();
    a.set_state(3, 1);
    assert!(!a.updated.contains(&3), "1 to 1");
}

/// The flag is only ever set here: lowering to 0 leaves it.
#[test]
fn set_plot_action_state_0x006fd150_never_clears_updated() {
    let mut a = three();
    a.set_state(1, 1);
    a.set_state(1, 0);
    assert!(a.updated.contains(&1));
}

/// 0x006FD2BC-0x006FD2C5: to 0 the action's slot is emptied; the others stay where they are.
#[test]
fn set_plot_action_state_0x006fd150_to_0_empties_its_slot_in_place() {
    let mut a = three();
    a.set_state(1, 1);
    a.set_state(2, 1);
    assert_eq!(a.shown, [1, 2, 0, 0, 0]);
    a.set_state(1, 0);
    assert_eq!(a.shown, [0, 2, 0, 0, 0]);
}

/// 0x006FD247: to 0 for an action not shown touches no slot.
#[test]
fn set_plot_action_state_0x006fd150_to_0_not_shown_changes_no_slot() {
    let mut a = three();
    a.set_state(1, 1);
    a.set_state(2, 0);
    assert_eq!(a.shown, [1, 0, 0, 0, 0]);
}

/// 0x006FD2FF-0x006FD32F: from 0 to anything else the action takes the first empty slot, whatever its set; not
/// twice, and not where no slot is empty.
#[test]
fn set_plot_action_state_0x006fd150_raised_from_0_takes_the_first_empty_slot() {
    let mut a = three();
    a.set_state(1, 1);
    a.set_state(2, 1);
    a.set_state(1, 0);
    a.set_state(3, 4);
    assert_eq!(
        a.shown,
        [3, 2, 0, 0, 0],
        "set 2's action in set 1's list, the first empty slot"
    );
    a.set_state(3, 0);
    a.shown = vec![3, 0, 0, 0, 0];
    a.set_state(3, 1);
    assert_eq!(a.shown, [3, 0, 0, 0, 0], "already shown: not again");
    let mut full = PlotActions::default();
    full.load_table((1..=6).map(|id| (id, 1)));
    full.set_set(1);
    for id in 1..=6 {
        full.set_state(id, 1);
    }
    assert_eq!(full.shown, [1, 2, 3, 4, 5], "no empty slot: not taken");
    let mut hidden = three();
    hidden.set_set(0);
    hidden.set_state(1, 1);
    assert!(hidden.shown.is_empty(), "no list: nothing taken");
}

/// 0x006FD1C5: a change between two non-zero states takes no slot.
#[test]
fn set_plot_action_state_0x006fd150_between_non_zero_states_takes_no_slot() {
    let mut a = PlotActions::default();
    a.load_table([(1, 1)]);
    a.set_state(1, 2);
    a.set_set(1);
    assert_eq!(a.shown, [1, 0, 0, 0, 0]);
    a.shown[0] = 0;
    a.set_state(1, 1);
    assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS], "2 to 1: not put in");
}
