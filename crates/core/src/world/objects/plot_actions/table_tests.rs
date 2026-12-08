use super::test_support::{Defines, army, local};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O, String as S};
use crate::world::objects::plot_actions::{ARMY_INFO_DEFAULT_COUNT, PLOT_ACTION_DEFINES, PlotActions};

fn loaded(rows: Vec<(Option<i32>, Option<i32>)>) -> PlotActions {
    let mut a = PlotActions::default();
    a.load_army_infos_from_gda(&Defines(rows));
    a
}

/// 0x006FDA69: `FindTable(0x8E)`: the actions come from table 0x8E's rows alone; another table's rows make none.
#[test]
fn load_army_infos_from_gda_0x006fda30_reads_plotactiondefines() {
    struct Other;
    impl crate::world::game::Data for Other {
        fn m2da_int(&self, table: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            (table != PLOT_ACTION_DEFINES).then_some(1)
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table != PLOT_ACTION_DEFINES).then_some(3)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table != PLOT_ACTION_DEFINES).then_some(index + 1)
        }
    }

    assert_eq!(PLOT_ACTION_DEFINES, 0x8E);
    let mut a = PlotActions::default();
    a.load_army_infos_from_gda(&Other);
    assert!(a.table.is_empty());
    assert_eq!(loaded(vec![(Some(4), Some(2))]).table, [(4, 2)]);
}

/// 0x006FDABE-0x006FDAF9: a row with both cells read and non-zero is an action of that id and set.
#[test]
fn load_army_infos_from_gda_0x006fda30_a_full_row_is_an_action() {
    let a = loaded(vec![(Some(9), Some(2))]);
    assert_eq!(a.table, [(9, 2)]);
    assert_eq!(a.find_army_info_by_id(9), Some(0));
}

/// 0x006FDAC7: an ID of 0 is passed by.
#[test]
fn load_army_infos_from_gda_0x006fda30_an_id_of_0_is_passed_by() {
    let a = loaded(vec![(Some(0), Some(1)), (Some(3), Some(1))]);
    assert_eq!(a.table, [(3, 1)]);
}

/// 0x006FDACE: an ActionSet of 0 is passed by, so the action is never on the bar.
#[test]
fn load_army_infos_from_gda_0x006fda30_an_action_set_of_0_is_passed_by() {
    let mut a = loaded(vec![(Some(2), Some(0)), (Some(3), Some(1))]);
    assert_eq!(a.table, [(3, 1)]);
    a.set_state(2, 1);
    assert_eq!(a.get_plot_action_state(2), 0, "not an action");
}

/// 0x006FDABE-0x006FDAC0 (`AND BL, AL; JZ`): a row where either getter answers false is passed by.
#[test]
fn load_army_infos_from_gda_0x006fda30_a_cell_missing_is_passed_by() {
    let a = loaded(vec![(None, Some(1)), (Some(5), None), (Some(6), Some(1))]);
    assert_eq!(a.table, [(6, 1)]);
}

/// 0x006FDB16-0x006FDB22: the actions in the table's row order, not by id.
#[test]
fn load_army_infos_from_gda_0x006fda30_keeps_the_row_order() {
    let a = loaded(vec![(Some(12), Some(2)), (Some(1), Some(1)), (Some(7), Some(2))]);
    assert_eq!(a.table, [(12, 2), (1, 1), (7, 2)]);
}

/// 0x006FDA77 and 0x006FDA8E: no table, or one with no rows, makes no action.
#[test]
fn load_army_infos_from_gda_0x006fda30_no_table_makes_nothing() {
    const MISSING: crate::test_support::Tables = crate::test_support::Tables {
        ..crate::test_support::Tables::NONE
    };
    let mut a = PlotActions::default();
    a.load_army_infos_from_gda(&MISSING);
    assert!(a.table.is_empty());
    assert!(loaded(Vec::new()).table.is_empty());
}

/// `ArmyInfo::ArmyInfo` (0x006FCBD0): an action starts at state 0, count -1, not Updated, with no cooldown.
#[test]
fn load_army_infos_from_gda_0x006fda30_an_action_starts_as_the_constructor_makes_it() {
    let a = loaded(vec![(Some(1), Some(1))]);
    assert_eq!(a.get_plot_action_state(1), 0);
    assert_eq!(a.get_plot_action_count(1), ARMY_INFO_DEFAULT_COUNT);
    assert_eq!(ARMY_INFO_DEFAULT_COUNT, -1);
    assert!(!a.updated.contains(&1));
    assert!(!a.cooldowns.contains_key(&1));
    assert_eq!(a.get_plot_action_count(2), 0, "an id the list lacks answers 0");
}

/// A script's first plot-action command loads the table from the host's data (`Functions::plot_action_table`), so
/// GetPlotActionCount of an action no script touched answers the constructor's -1.
#[test]
fn load_army_infos_from_gda_0x006fda30_the_scripts_see_the_loaded_list() {
    let (mut w, _, target) = army();
    w.plots_mut().actions = PlotActions::default();
    let defines = Defines(vec![(Some(4), Some(1))]);
    // SetLocalInt(target, "count", GetPlotActionCount(4)).
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(I(4)),
        Op::Action { command: crate::scripting::commands::names::GET_PLOT_ACTION_COUNT, args: 1 },
        Op::Const(S("count".into())),
        Op::Const(O(target)),
        Op::Action { command: crate::scripting::commands::names::SET_LOCAL_INT, args: 3 },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("count", ops));
    let mut machine = Machine::default();
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&defines);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(local(&w, target, "count"), ARMY_INFO_DEFAULT_COUNT);
    assert_eq!(w.plots().actions.table, [(4, 1)]);
}
