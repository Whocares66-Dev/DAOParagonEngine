use super::{PLOT_ACTION_DEFINES, PlotActions};
use crate::math::Vec3;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;

pub(super) fn actions() -> PlotActions {
    let mut a = PlotActions::default();
    a.load_table([(1, 1), (2, 1)]);
    a
}

/// Actions 1 to 4 of set 1 and 5, 6 of set 2, with the states given (stored as a load stores them, no slot
/// touched).
pub(super) fn with_states(states: &[(i32, i32)]) -> PlotActions {
    let mut a = PlotActions::default();
    a.load_table([(1, 1), (5, 2), (2, 1), (3, 1), (6, 2), (4, 1)]);
    for &(id, state) in states {
        a.read_from_save(id, state, 0, None);
    }
    a
}

/// A plot-action command run over `w` with `pushed` on the stack, the last pushed on top, and `data` the host's
/// tables (none: the world's own): whether the call succeeded and the stack after.
pub(super) fn run_action(
    w: &mut crate::world::World,
    command: u16,
    args: u8,
    pushed: &[Value],
    data: Option<&dyn crate::world::game::Data>,
) -> (bool, Vec<Value>) {
    let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    let ok = machine.run(&script, &mut f).is_ok();
    (ok, machine.stack().to_vec())
}

/// A plotactiondefines of its own: each row's ID and ActionSet cell, `None` for a cell whose getter (the table's
/// slot +0x48, 0x006FDAA6 and 0x006FDABC) answers false.
pub(super) struct Defines(pub(super) Vec<(Option<i32>, Option<i32>)>);

impl crate::world::game::Data for Defines {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != PLOT_ACTION_DEFINES || column != "ActionSet" {
            return None;
        }
        self.0.iter().find(|r| r.0 == Some(row))?.1
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == PLOT_ACTION_DEFINES).then_some(self.0.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == PLOT_ACTION_DEFINES).then_some(())?;
        self.0.get(usize::try_from(index).ok()?)?.0
    }
}

/// A world for `ArmyControl::UpdateCooldowns` (0x006FC7B0): a controlled hero, a target with the script "t", and
/// the actions 1 and 2 of set 1 and 3 of set 2; 1 and 3 have state 1 and set 1 is shown, so the shown list is [1,
/// 0, 0, 0, 0] (2, state 0, and 3, of set 2, are not on it).
pub(super) fn army() -> (crate::world::World, u32, u32) {
    let (mut w, area) = crate::test_support::world();
    let hero = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let target = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.script_state_mut(target).unwrap().script = "t".into();
    // What the tests' scripts keep on the target, declared as its template declares its variables.
    crate::test_support::declare_ints(&mut w, target, &["count", "heard", "own", "named"]);
    w.party_state_mut().selection.put(&[hero]);
    w.plots_mut().actions.load_table([(1, 1), (2, 1), (3, 2)]);
    w.plots_mut().actions.set_state(1, 1);
    w.plots_mut().actions.set_state(3, 1);
    w.plots_mut().actions.set_set(1);
    assert_eq!(w.plots().actions.shown, [1, 0, 0, 0, 0]);
    (w, hero, target)
}

pub(super) fn local(w: &crate::world::World, o: u32, name: &str) -> i32 {
    w.script_state(o).unwrap().locals.ints.get(name).copied().unwrap_or(0)
}

/// Actions 1 and 2 of set 1 and 3 of set 2, set 1 shown with none of them on: five empty slots.
pub(super) fn three() -> PlotActions {
    let mut a = PlotActions::default();
    a.load_table([(1, 1), (2, 1), (3, 2)]);
    a.set_set(1);
    a
}
