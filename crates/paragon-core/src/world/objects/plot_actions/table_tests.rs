use super::test_support::{Defines, army, local};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O, String as S};
use crate::world::objects::plot_actions::PlotActions;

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
            (table != 0x8E).then_some(1)
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table != 0x8E).then_some(3)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table != 0x8E).then_some(index + 1)
        }
    }

    let mut a = PlotActions::default();
    a.load_army_infos_from_gda(&Other);
    assert!(a.table.is_empty());
    assert_eq!(loaded(vec![(Some(4), Some(2))]).rows(), [(4, 2)]);
    assert!(loaded(Vec::new()).table.is_empty());
    let mut missing = PlotActions::default();
    missing.load_army_infos_from_gda(&crate::test_support::Tables::NONE);
    assert!(missing.table.is_empty());
}

/// LoadArmyInfosFromGda (0x006FDA30) requires both reads to succeed and both values
/// to be nonzero. A skipped row must not prevent reading the next row.
#[test]
fn missing_or_zero_cells_exclude_only_that_action() {
    for row in [(Some(0), Some(1)), (Some(2), Some(0)), (None, Some(1)), (Some(5), None)] {
        let mut a = loaded(vec![row, (Some(3), Some(1))]);
        assert_eq!(a.rows(), [(3, 1)], "{row:?}");
        if let Some(id) = row.0 {
            a.set_state(id, 1);
            assert_eq!(a.get_plot_action_state(id), 0, "{row:?}");
        }
    }
}

/// 0x006FDB16-0x006FDB22: the actions in the table's row order, not by id.
#[test]
fn load_army_infos_from_gda_0x006fda30_keeps_the_row_order() {
    let a = loaded(vec![(Some(12), Some(2)), (Some(1), Some(1)), (Some(7), Some(2))]);
    assert_eq!(a.rows(), [(12, 2), (1, 1), (7, 2)]);
}

/// `ArmyInfo::ArmyInfo` (0x006FCBD0): an action starts at state 0, count -1, not Updated, with no cooldown.
#[test]
fn load_army_infos_from_gda_0x006fda30_an_action_starts_as_the_constructor_makes_it() {
    let a = loaded(vec![(Some(1), Some(1))]);
    assert_eq!(a.get_plot_action_state(1), 0);
    assert_eq!(a.get_plot_action_count(1), -1);
    assert!(!a.info(1).unwrap().updated);
    assert!(a.info(1).unwrap().cooldown.is_none());
    assert_eq!(a.get_plot_action_count(2), 0, "an id the list lacks answers 0");
}

/// A script's first plot-action command loads the table from the host's data (`plot_action_table`), so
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
    f.game.tables = &defines;
    machine.run(&script, &mut f).unwrap();
    assert_eq!(local(&w, target, "count"), -1);
    assert_eq!(w.plots().actions.rows(), [(4, 1)]);
}
