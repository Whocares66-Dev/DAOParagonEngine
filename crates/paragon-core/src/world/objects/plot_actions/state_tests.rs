use super::test_support::{Defines, army, run_action, three, with_states};
use crate::scripting::commands::names::{GET_PLOT_ACTION_COUNT, GET_PLOT_ACTION_STATE};
use crate::scripting::value::Value::{self, Float as F, Int as I};
use crate::world::objects::plot_actions::PlotActions;

/// ForScript_SetPlotActionSet (0x006FDB40) clears the bar for set 0 without
/// changing NewActionSet. Any other set raises it, including an empty set.
#[test]
fn set_zero_preserves_the_new_set_flag_and_clears_the_bar() {
    for (set, first) in [(1, 1), (7, 0), (9, 0)] {
        let mut a = with_states(&[(1, 1)]);
        a.set_set(set);
        assert_eq!(a.set, set);
        assert_eq!(a.shown_ids(), [first, 0, 0, 0, 0]);
        assert!(a.new_set);
        a.set_set(0);
        assert_eq!(a.set, 0);
        assert!(a.shown.is_empty());
        assert!(a.new_set);
        a.new_set = false;
        a.set_set(0);
        assert!(!a.new_set);
    }
}

/// 0x006FDBA9: the old list is cleared first; a slot shown before that does not qualify now is gone.
#[test]
fn set_plot_action_set_0x006fdb40_clears_the_old_list() {
    let mut a = with_states(&[(1, 1), (5, 1)]);
    a.set_set(1);
    a.set_state(5, 0);
    a.set_state(6, 1);
    assert_eq!(
        a.shown_ids(),
        [1, 6, 0, 0, 0],
        "set 2's action taken into an empty slot"
    );
    a.set_set(1);
    assert_eq!(a.shown_ids(), [1, 0, 0, 0, 0]);
}

/// 0x006FDB40 includes every nonzero state from this set alone, padded to five.
#[test]
fn selecting_a_set_filters_other_sets_and_hidden_actions() {
    let mut a = with_states(&[(1, 0), (2, 1), (5, 1), (6, 3)]);
    for (set, shown) in [(1, [2, 0, 0, 0, 0]), (2, [5, 6, 0, 0, 0]), (3, [0; 5])] {
        a.set_set(set);
        assert_eq!(a.shown_ids(), shown, "set {set}");
    }
    a.set_state(1, 1);
    a.set_state(2, 2);
    a.set_state(3, -1);
    a.set_set(1);
    assert_eq!(a.shown_ids(), [1, 2, 3, 0, 0]);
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
    assert_eq!(a.shown_ids(), [4, 2, 3, 0, 0]);
}

/// 0x006FDC6B-0x006FDC6E pads short lists but never truncates longer ones.
#[test]
fn set_plot_action_set_0x006fdb40_five_or_more_are_kept_whole() {
    for ids in [&[1, 2, 3, 4, 5][..], &[1, 2, 3, 4, 5, 6, 7]] {
        let mut a = PlotActions::default();
        a.load_table(ids.iter().map(|&id| (id, 1)));
        for &id in ids {
            a.read_from_save(id, 1, 0, None);
        }
        a.set_set(1);
        assert_eq!(a.shown_ids(), ids);
    }
}

/// The script command (`SETPLOTACTIONSET` 0x006658E0) loads the table first, so a set chosen before any other
/// plot-action command lists the table's actions (none on yet: each starts at state 0, `ArmyInfo::ArmyInfo`
/// 0x006FCBD0).
#[test]
fn set_plot_action_set_0x006fdb40_the_script_command_lists_the_loaded_table() {
    let (mut w, _) = crate::test_support::world();
    let defines = Defines(vec![(Some(4), Some(2)), (Some(8), Some(2))]);
    let (ok, _) = run_action(
        &mut w,
        crate::scripting::commands::names::SET_PLOT_ACTION_SET,
        1,
        &[I(2)],
        Some(&defines),
    );
    assert!(ok);
    assert_eq!(w.plots().actions.rows(), [(4, 2), (8, 2)]);
    assert_eq!(w.plots().actions.shown_ids(), [0; 5]);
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
    let (mut w, _) = crate::test_support::world();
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

/// SETPLOTACTIONSENABLED (0x00665930) pops one int, leaves the cell below
/// and stores its truth value (0x006FC450). ArmyControl starts enabled (0x006FD580).
#[test]
fn enabling_plot_actions_uses_one_integer_and_preserves_the_stack_below() {
    let (mut w, _, _) = army();
    assert!(w.plots().actions.enabled);
    for (value, expected) in [(0, false), (1, true), (0, false), (-1, true), (0, false), (7, true)] {
        let (ok, stack) = run_set_plot_actions_enabled(&mut w, I(value));
        assert!(ok);
        assert_eq!(stack, [I(9)]);
        assert_eq!(w.plots().actions.enabled, expected, "{value}");
    }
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
    assert!(run_set_plot_actions_enabled(&mut w, I(0)).0);
    assert!(!w.plots().actions.enabled);
    let a = &w.plots().actions;
    assert_eq!(a.set, before.set);
    assert_eq!(a.shown_ids(), before.shown_ids());
    assert_eq!(a.table, before.table);
    assert_eq!(a.new_set, before.new_set);
    assert_eq!(a.table, before.table);
}

/// ForScript_SetPlotActionsEnabled (0x006FC450) notifies the bar. Use the same view
/// conversion as paragon-engine's ui::army::sync.
#[test]
fn army_bar_reads_the_enabled_flag_after_each_command() {
    use crate::gui::panels::army::{ArmyView, get};
    let (mut w, _, _) = army();
    for (value, expected) in [(0, "0"), (2, "1")] {
        assert!(run_set_plot_actions_enabled(&mut w, I(value)).0);
        let view = ArmyView::of(&w.plots().actions);
        assert_eq!(
            get(Some(&view), "ArmyControl.Enabled").flatten().as_deref(),
            Some(expected)
        );
    }
}

/// SETPLOTACTIONSTATE (0x00665980) pops the action ID then the state and pushes nothing.
#[test]
fn set_plot_action_state_0x00665980_pops_the_id_then_the_state() {
    for state in [7, 1] {
        let (mut w, _, _) = army();
        let (ok, stack) = run_set_plot_action_state(&mut w, &[I(9), I(state), I(2)]);
        assert!(ok);
        assert_eq!(stack, [I(9)]);
        assert_eq!(w.plots().actions.get_plot_action_state(2), state);
        assert_eq!(w.plots().actions.get_plot_action_state(7), 0);
    }
}

/// A missing action (FindArmyInfoById 0x006FCA50) is skipped by both setters
/// (0x006FD150, 0x006FD050). ID 0 denotes a padded slot, never a real action.
#[test]
fn unknown_action_commands_leave_the_bar_and_counters_alone() {
    for (id, count, empty) in [(9, 5, false), (9, 4, true), (0, 4, false)] {
        let (mut w, _, _) = army();
        if empty {
            w.plots_mut().actions = three();
        }
        let before = w.plots().actions.clone();
        assert!(run_set_plot_action_state(&mut w, &[I(1), I(id)]).0);
        assert!(run_set_plot_action_count(&mut w, &[I(count), I(id)]).0);
        let a = &w.plots().actions;
        assert_eq!(a.get_plot_action_state(id), 0);
        assert_eq!(a.get_plot_action_count(id), 0);
        assert_eq!(a.table, before.table);
        assert_eq!(a.shown_ids(), before.shown_ids());
    }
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
        assert_eq!(w.plots().actions.shown_ids(), [1, 0, 0, 0, 0], "{case}");
    }
}

/// Through ForScript_SetPlotActionState (0x006FD150): 0 to 1 takes the first empty slot and flags Updated; back to
/// 0 empties the slot.
#[test]
fn set_plot_action_state_0x00665980_raises_and_hides_on_the_shown_list() {
    let (mut w, _, _) = army();
    run_set_plot_action_state(&mut w, &[I(1), I(2)]);
    assert_eq!(w.plots().actions.shown_ids(), [1, 2, 0, 0, 0]);
    assert!(w.plots().actions.info(2).unwrap().updated);
    run_set_plot_action_state(&mut w, &[I(0), I(2)]);
    assert_eq!(w.plots().actions.shown_ids(), [1, 0, 0, 0, 0]);
}

/// SETPLOTACTIONCOUNT (0x00665A50) pops the action ID then the signed count.
/// ForScript_SetPlotActionCount (0x006FD050) changes only that action's count.
#[test]
fn count_command_updates_only_the_requested_action_and_pushes_nothing() {
    let (mut w, _, _) = army();
    // ID 2 is hidden. ID 1 is shown and must reflect every change in ArmyControl.Health.
    for count in [4, 0, -2, 1, 3, -1, -7, 6, i32::MAX, i32::MIN] {
        let (ok, stack) = run_set_plot_action_count(&mut w, &[I(9), I(count), I(2)]);
        assert!(ok);
        assert_eq!(stack, [I(9)]);
        assert_eq!(w.plots().actions.get_plot_action_count(2), count, "{count}");
        assert_eq!(w.plots().actions.get_plot_action_count(1), -1);
    }
    let a = &mut w.plots_mut().actions;
    for count in [4, -1, 2, 0, -5, i32::MAX, i32::MIN] {
        a.set_plot_action_count(1, count);
        assert_eq!(a.get_plot_action_count(1), count);
        assert_eq!(crate::gui::panels::army::ArmyView::of(a).slots[0].health, count);
    }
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
        assert_eq!(w.plots().actions.get_plot_action_count(2), -1, "{case}");
    }
}

/// Only the found action's +0x7C is written: the other actions' counts, the states, Updated, the shown list, the
/// set and the cooldowns are as they were.
#[test]
fn set_plot_action_count_0x006fd050_writes_only_that_actions_count() {
    let (mut w, _, _) = army();
    w.plots_mut().actions.set_plot_action_count(3, 8);
    w.plots_mut().actions.set_plot_action_cooldown(1, 3.0, 7, 0, 0, "");
    let before = w.plots().actions.clone();
    assert!(run_set_plot_action_count(&mut w, &[I(6), I(1)]).0);
    let a = &w.plots().actions;
    assert_eq!(a.get_plot_action_count(1), 6);
    assert_eq!(a.get_plot_action_count(3), 8);
    assert_eq!(a.get_plot_action_count(2), -1);
    let rest = |p: &PlotActions| -> Vec<_> {
        p.table
            .iter()
            .map(|i| (i.state, i.updated, i.cooldown.clone()))
            .collect()
    };
    assert_eq!(rest(a), rest(&before));
    assert_eq!(a.shown_ids(), before.shown_ids());
    assert_eq!(a.set, before.set);
    assert_eq!(a.new_set, before.new_set);
}

/// GetPlotActionCount (0x00665AB0, 0x006FD080) replaces the action ID with
/// the saved count. Unset actions start at -1 (0x006FCBD0), missing IDs return 0.
#[test]
fn get_count_replaces_the_id_with_the_count_or_default() {
    for (id, count, expected) in [
        (2, Some(5), 5),
        (2, Some(0), 0),
        (2, Some(-3), -3),
        (1, None, -1),
        (2, None, -1),
        (3, None, -1),
        (0, None, 0),
        (9, None, 0),
        (9, Some(4), 0),
    ] {
        let (mut w, _, _) = army();
        if let Some(value) = count {
            w.plots_mut().actions.read_from_save(id, 0, value, None);
        }
        let (ok, stack) = run_action(&mut w, GET_PLOT_ACTION_COUNT, 1, &[I(9), I(id)], None);
        assert!(ok);
        assert_eq!(stack, [I(9), I(expected)], "id {id}, saved {count:?}");
    }
}

/// GETPLOTACTIONCOUNT (0x00665AB0) and GETPLOTACTIONSTATE (0x006659E0) both
/// stop on a failed StackPopInteger (0x00A2F3C0). RunLoadedScript (0x00A31D00)
/// restores the stack to its entry depth on error.
#[test]
fn plot_action_getters_reject_non_integer_ids_without_pushing() {
    for command in [GET_PLOT_ACTION_COUNT, GET_PLOT_ACTION_STATE] {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(1, 6);
        let (ok, stack) = run_action(&mut w, command, 1, &[I(9), F(1.0)], None);
        assert!(!ok);
        assert!(stack.is_empty());
    }
}

/// A getter may be the first script command: plot_action_table loads the host's plotactiondefines before reading, so
/// the action answers its constructor's count -1 (0x006FCBD0), not the 0 of an id the list lacks.
#[test]
fn plot_action_getters_load_the_table_on_first_use() {
    let defines = Defines(vec![(Some(4), Some(2))]);
    for (command, expected) in [(GET_PLOT_ACTION_COUNT, -1), (GET_PLOT_ACTION_STATE, 0)] {
        let (mut w, _) = crate::test_support::world();
        let (ok, stack) = run_action(&mut w, command, 1, &[I(4)], Some(&defines));
        assert!(ok);
        assert_eq!(stack, [I(expected)]);
    }
}

/// GETPLOTACTIONSTATE (0x006659E0, 0x006FD020) replaces the action ID with
/// the state. Both an unset state and an unknown action read as zero.
#[test]
fn get_state_replaces_the_id_with_the_state_or_zero() {
    for (id, state, expected) in [
        (2, Some(1), 1),
        (2, Some(7), 7),
        (2, Some(-3), -3),
        (2, Some(0), 0),
        (2, None, 0),
        (9, Some(4), 0),
    ] {
        let (mut w, _, _) = army();
        if let Some(value) = state {
            if id == 9 {
                w.plots_mut().actions.read_from_save(id, value, 0, None);
            } else {
                w.plots_mut().actions.set_state(id, value);
            }
        }
        let (ok, stack) = run_action(&mut w, GET_PLOT_ACTION_STATE, 1, &[I(9), I(id)], None);
        assert!(ok);
        assert_eq!(stack, [I(9), I(expected)]);
    }
}

/// `ForScript_GetPlotActionState` (0x006FD020): an action of the list answers its state as last stored (+0x6C read
/// at 0x006FD034), the one SetPlotActionState set, every action by its own.
#[test]
fn for_script_get_plot_action_state_0x006fd020_answers_the_stored_state() {
    let mut a = PlotActions::default();
    a.load_table([(4, 1), (5, 1)]);
    for state in [1, 7, -3, 0, 2] {
        a.set_state(4, state);
        assert_eq!(a.get_plot_action_state(4), state);
    }
    a.set_state(5, 7);
    a.set_state(4, 3);
    assert_eq!(a.get_plot_action_state(4), 3);
    assert_eq!(a.get_plot_action_state(5), 7);
    // ArmyInfo::ReadFromSave (0x006FD0B0) receives the UInt16 already decoded by paragon-formats.
    a.army_control_read_from_save(&[[5, 65530, 0, 0]], true, 1);
    assert_eq!(a.get_plot_action_state(5), 65530);
    assert_eq!(a.shown_ids(), [4, 5, 0, 0, 0]);
}

/// An id `FindArmyInfoById` (0x006FCA50) does not find answers 0 (ESI zeroed at 0x006FD026, returned at
/// 0x006FD03D), a state stored for it all the same; an action with no ActionSet is not in the list (`load_table`).
#[test]
fn for_script_get_plot_action_state_0x006fd020_an_id_not_in_the_list_answers_0() {
    let mut a = PlotActions::default();
    a.load_table([(4, 1), (6, 0)]);
    a.read_from_save(9, 5, 0, None);
    a.read_from_save(6, 5, 0, None);
    assert_eq!(a.get_plot_action_state(9), 0);
    assert_eq!(a.get_plot_action_state(6), 0);
    let mut empty = PlotActions::default();
    empty.read_from_save(4, 2, 0, None);
    assert_eq!(empty.get_plot_action_state(4), 0);
}

/// ForScript_SetPlotActionState (0x006FD150) raises Updated only on transitions
/// from 0 or 2 to 1, and does not clear an existing flag.
#[test]
fn updated_depends_on_the_previous_state_and_persists_when_hidden() {
    for (old, new, expected) in [
        (0, 1, true),
        (2, 1, true),
        (1, 1, false),
        (3, 1, false),
        (0, 2, false),
        (0, 3, false),
    ] {
        let mut a = three();
        a.read_from_save(1, old, 0, Some(false));
        a.set_state(1, new);
        assert_eq!(a.info(1).unwrap().updated, expected, "{old} -> {new}");
        a.set_state(1, 0);
        assert_eq!(a.info(1).unwrap().updated, expected, "hidden after {old} -> {new}");
    }
}

/// SetPlotActionState (0x006FD150) leaves the rest of the bar in place
/// whether the hidden action already occupied a slot or had none.
#[test]
fn hiding_an_action_never_shifts_another_slot() {
    for (second, hide, expected) in [(1, 1, [0, 2, 0, 0, 0]), (0, 2, [1, 0, 0, 0, 0])] {
        let mut a = three();
        a.set_state(1, 1);
        a.set_state(2, second);
        a.set_state(hide, 0);
        assert_eq!(a.shown_ids(), expected);
    }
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
        a.shown_ids(),
        [3, 2, 0, 0, 0],
        "set 2's action in set 1's list, the first empty slot"
    );
    a.set_state(3, 0);
    a.set_state(2, 0);
    a.set_state(3, 1);
    a.read_from_save(3, 0, 0, None);
    a.set_state(3, 1);
    assert_eq!(a.shown_ids(), [3, 0, 0, 0, 0], "already shown: not again");
    let mut full = PlotActions::default();
    full.load_table((1..=6).map(|id| (id, 1)));
    full.set_set(1);
    for id in 1..=6 {
        full.set_state(id, 1);
    }
    assert_eq!(full.shown_ids(), [1, 2, 3, 4, 5], "no empty slot: not taken");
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
    assert_eq!(a.shown_ids(), [1, 0, 0, 0, 0]);
    a.set_set(2);
    a.set_state(1, 1);
    assert_eq!(a.shown_ids(), [0; 5], "2 to 1: not put in");
}
