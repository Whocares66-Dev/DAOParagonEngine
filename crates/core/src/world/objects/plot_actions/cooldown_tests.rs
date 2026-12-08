use super::test_support::{actions, army, local};
use crate::game::Game;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
use crate::world::objects::plot_actions::cooldowns::update_army_cooldowns;
use crate::world::objects::plot_actions::{Cooldown, PlotActions};
use std::collections::HashMap;

/// 0x006FCF77: an id the list lacks (`FindArmyInfoById` null) sets nothing.
#[test]
fn set_plot_action_cooldown_0x006fcf40_an_unknown_action_sets_nothing() {
    let mut a = actions();
    a.set_plot_action_cooldown(9, 5.0, 7, 0, 0, "");
    assert!(a.cooldowns.is_empty());
}

/// 0x006FCF7F-0x006FCF88: a negative time sets nothing and leaves a cooldown under way as it was; 0 is taken.
#[test]
fn set_plot_action_cooldown_0x006fcf40_a_negative_time_sets_nothing() {
    let mut a = actions();
    a.set_plot_action_cooldown(1, -1.0, 7, 0, 0, "");
    assert!(a.cooldowns.is_empty());
    a.set_plot_action_cooldown(1, 5.0, 7, 1, 2, "s");
    let before = a.cooldowns[&1].clone();
    a.set_plot_action_cooldown(1, -0.5, 8, 3, 4, "t");
    assert_eq!(a.cooldowns[&1], before);
    a.set_plot_action_cooldown(2, 0.0, 7, 0, 0, "");
    assert_eq!(a.cooldowns[&2].total, 0.0, "0 is taken");
}

/// 0x006FCF90-0x006FCFBA: the time is the total and the time left, and the percent left is 1.
#[test]
fn set_plot_action_cooldown_0x006fcf40_starts_full() {
    let mut a = actions();
    a.set_plot_action_cooldown(1, 5.0, 7, 0, 0, "");
    let c = &a.cooldowns[&1];
    assert_eq!(c.total, 5.0);
    assert_eq!(c.remaining, 5.0);
    assert_eq!(c.percent, 1.0);
}

/// 0x006FCFC8-0x006FCFE5: the event type, caller, target and script are kept as given.
#[test]
fn set_plot_action_cooldown_0x006fcf40_keeps_the_event_caller_target_and_script() {
    let mut a = actions();
    a.set_plot_action_cooldown(1, 5.0, 1001, 11, 12, "named");
    let c = &a.cooldowns[&1];
    assert_eq!(
        (c.event, c.caller, c.target, c.script.as_str()),
        (1001, 11, 12, "named")
    );
}

/// A second call overwrites the whole cooldown, one still running too.
#[test]
fn set_plot_action_cooldown_0x006fcf40_a_second_call_starts_it_again() {
    let (mut w, _, target) = army();
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 4.0, 7, 1, target, "a");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 3.0);
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 10.0, 8, 2, target + 1, "");
    assert_eq!(
        w.plots().actions.cooldowns[&1],
        Cooldown {
            total: 10.0,
            remaining: 10.0,
            percent: 1.0,
            event: 8,
            caller: 2,
            target: target + 1,
            script: String::new(),
        }
    );
}

/// `FindArmyInfoById` (0x006FCA50) keeps the last match: with a repeated id in the table the call still takes it.
#[test]
fn set_plot_action_cooldown_0x006fcf40_takes_a_repeated_id() {
    let mut a = PlotActions::default();
    a.load_table([(1, 1), (2, 1), (1, 2)]);
    assert_eq!(a.find_army_info_by_id(1), Some(2));
    a.set_plot_action_cooldown(1, 5.0, 7, 0, 0, "");
    assert_eq!(a.cooldowns[&1].remaining, 5.0);
}

/// `ScriptCommand::SETPLOTACTIONCOOLDOWN` (0x00665B20) passes the command's caller (its +8) as the cooldown's +0xC4
/// and the popped object as its target (+0xC8).
#[test]
fn set_plot_action_cooldown_0x006fcf40_the_caller_is_the_scripts() {
    let (mut w, hero, target) = army();
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(S("named".into())),
        Op::Const(O(target)),
        Op::Const(I(1001)),
        Op::Const(F(5.0)),
        Op::Const(I(1)),
        Op::Action { command: crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN, args: 5 },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("caller", ops));
    let mut machine = Machine::default();
    machine.caller = hero;
    let mut f = crate::scripting::delivery::functions(&mut w);
    machine.run(&script, &mut f).unwrap();
    let c = &w.plots().actions.cooldowns[&1];
    assert_eq!((c.caller, c.target, c.event, c.total), (hero, target, 1001, 5.0));
    assert_eq!(c.script, "named");
}

/// `ScriptCommand::SETPLOTACTIONCOOLDOWN` (0x00665B20): with five arguments it pops the id, the seconds, the event,
/// the target and the script (0x00665B5D-0x00665BD7), and pushes nothing (`XOR EAX,EAX` at 0x00665C53).
#[test]
fn set_plot_action_cooldown_0x00665b20_pops_five_and_pushes_nothing() {
    let (mut w, hero, target) = army();
    let left = crate::test_support::call(
        &mut w,
        hero,
        crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
        &[I(1), F(5.0), I(7), O(target), S("named".into())],
    );
    assert!(left.is_empty());
    let c = &w.plots().actions.cooldowns[&1];
    assert_eq!(
        (c.total, c.event, c.target, c.script.as_str()),
        (5.0, 7, target, "named")
    );
}

/// 0x00665BBD: with four arguments the script is not popped (`CMP argc,5 / JL`); it stays the empty string built at
/// 0x00665BB8, and the value under the four arguments is left on the stack.
#[test]
fn set_plot_action_cooldown_0x00665b20_four_arguments_leave_the_stack_below() {
    let (mut w, hero, target) = army();
    let left = crate::test_support::call_counted(
        &mut w,
        hero,
        crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
        &[I(1), F(5.0), I(7), O(target), S("below".into())],
        4,
    );
    assert_eq!(left, [S("below".into())]);
    let c = &w.plots().actions.cooldowns[&1];
    assert_eq!((c.total, c.event, c.target), (5.0, 7, target));
    assert_eq!(c.script, "");
}

/// An empty fifth argument is popped and stored as the empty script, the same as a call of four.
#[test]
fn set_plot_action_cooldown_0x00665b20_an_empty_script_is_none() {
    let (mut w, hero, target) = army();
    let left = crate::test_support::call(
        &mut w,
        hero,
        crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
        &[I(2), F(3.0), I(7), O(target), S("".into())],
    );
    assert!(left.is_empty());
    assert_eq!(w.plots().actions.cooldowns[&2].script, "");
}

/// Each failed pop jumps to 0x00665BF1 (-639): a value of the wrong type fails the script and sets no cooldown.
#[test]
fn set_plot_action_cooldown_0x00665b20_a_wrong_type_fails_and_sets_nothing() {
    let (mut w, hero, target) = army();
    // The seconds given as an int: StackPopFloat (0x00665B7B) fails.
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(S("named".into())),
        Op::Const(O(target)),
        Op::Const(I(7)),
        Op::Const(I(5)),
        Op::Const(I(1)),
        Op::Action { command: crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN, args: 5 },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("wrong", ops));
    let mut machine = Machine::default();
    machine.caller = hero;
    let result = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
    assert!(result.is_err());
    assert!(w.plots().actions.cooldowns.is_empty());
}

/// The events given (`DeliverNow`'s are delivered at once).
fn queued(w: &crate::world::World) -> Vec<crate::scripting::events::Queued> {
    w.given_events().into_iter().map(|(_, q)| q.clone()).collect()
}

/// Scripts by name, each ending in a return.
#[derive(Default)]
struct Table(HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);

impl Table {
    fn with(mut self, name: &str, mut ops: Vec<crate::scripting::machine::Op>) -> Self {
        ops.push(crate::scripting::machine::Op::Retn);
        self.0.insert(
            name.into(),
            std::sync::Arc::new(crate::scripting::machine::Script::assemble(name, ops)),
        );
        self
    }
}

impl crate::scripting::events::Scripts for Table {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        self.0.get(name).cloned()
    }
}

/// `SetLocalInt(object, name, value)` (64).
fn set_int(object: u32, name: &str, value: i32) -> Vec<crate::scripting::machine::Op> {
    vec![
        Op::Const(I(value)),
        Op::Const(S(name.into())),
        Op::Const(O(object)),
        Op::Action {
            command: crate::scripting::commands::names::SET_LOCAL_INT,
            args: 3,
        },
    ]
}

/// 0x006FC7E5/0x006FC7EC: while the game is paused nothing loses time and nothing is sent.
#[test]
fn update_cooldowns_0x006fc7b0_does_nothing_while_paused() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
    w.set_paused(true);
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 2.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 1.0);
    assert_eq!(w.plots().actions.cooldowns[&1].percent, 1.0);
    assert!(queued(&w).is_empty());
}

/// 0x006FC809: with no controlled creature nothing loses time and nothing is sent.
#[test]
fn update_cooldowns_0x006fc7b0_does_nothing_with_no_controlled_creature() {
    let (mut w, _, target) = army();
    w.party_state_mut().selection.put(&[]);
    w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 2.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 1.0);
    assert!(queued(&w).is_empty());
}

/// 0x006FC7F2: the list walked is the shown one (+0x68), so an action of another set (3) or of state 0 (2) keeps
/// its time.
#[test]
fn update_cooldowns_0x006fc7b0_counts_down_only_the_shown_actions() {
    let (mut w, _, target) = army();
    for id in [1, 2, 3] {
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(id, 4.0, 7, 0, target, "");
    }
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 3.0);
    assert_eq!(w.plots().actions.cooldowns[&2].remaining, 4.0, "state 0: not shown");
    assert_eq!(w.plots().actions.cooldowns[&3].remaining, 4.0, "set 2: not shown");
    assert_eq!(w.plots().actions.cooldowns[&3].percent, 1.0);
}

/// With set 0 the shown list is empty (SetPlotActionSet 0x006FDB40), so no cooldown runs.
#[test]
fn update_cooldowns_0x006fc7b0_runs_nothing_with_no_set_shown() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 4.0, 7, 0, target, "");
    w.plots_mut().actions.set_set(0);
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 4.0);
}

/// 0x006FC84E-0x006FC859: an ended cooldown (0 left) is passed by: it keeps 0 and sends no second event.
#[test]
fn update_cooldowns_0x006fc7b0_passes_an_ended_cooldown_by() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(queued(&w).len(), 1);
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 0.0);
    assert_eq!(w.plots().actions.cooldowns[&1].percent, 0.0);
    assert_eq!(queued(&w).len(), 1, "sent once");
}

/// 0x006FC87C-0x006FC8D1: the time left loses dt and stops at 0, never below.
#[test]
fn update_cooldowns_0x006fc7b0_takes_dt_off_and_stops_at_0() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 4.0, 7, 0, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.5);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 2.5);
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 10.0);
    assert_eq!(w.plots().actions.cooldowns[&1].remaining, 0.0);
}

/// 0x006FC91B/0x006FC934: the percent is the time left over the time set.
#[test]
fn update_cooldowns_0x006fc7b0_percent_is_what_is_left_of_the_whole() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 4.0, 7, 0, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(w.plots().actions.cooldowns[&1].percent, 0.75);
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 5.0);
    assert_eq!(w.plots().actions.cooldowns[&1].percent, 0.0);
}

/// 0x006FC936-0x006FC941: the event is sent where the new time left is exactly 0, not while any is left.
#[test]
fn update_cooldowns_0x006fc7b0_sends_the_event_only_at_0() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 2.0, 7, 0, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert!(queued(&w).is_empty(), "time is left");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(queued(&w).len(), 1);
}

/// 0x006FC968-0x006FCA11: the event is of the cooldown's type, made by the controlled creature, int 0 the action's
/// id, no target of its own (the receiver stands in), for the cooldown's target, not the caller.
#[test]
fn update_cooldowns_0x006fc7b0_event_is_the_cooldowns_from_the_controlled_creature() {
    let (mut w, hero, target) = army();
    let caller = target + 100;
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 1.0, 1001, caller, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    let pending = w.given_events();
    assert_eq!(pending.len(), 1);
    let (to, q) = &pending[0];
    assert_eq!(*to, target);
    assert_eq!(q.event.kind, 1001);
    assert_eq!(q.event.creator, hero);
    assert_eq!(q.event.data.ints(), [1]);
    assert_eq!(q.event.target, crate::scripting::value::OBJECT_INVALID);
}

/// 0x006FC9DC-0x006FC9EF: the cooldown's script is the event's own script (+0x2C), not its string 0; with none,
/// none.
#[test]
fn update_cooldowns_0x006fc7b0_the_script_is_the_events_own() {
    let (mut w, _, target) = army();
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 1.0, 7, 0, target, "named");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    let q = queued(&w);
    assert_eq!(q[0].script.as_deref(), Some("named"));
    assert!(q[0].event.data.strings().is_empty(), "not string 0");
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
    update_army_cooldowns(&mut Game::new(&mut w, None, None), 1.0);
    assert_eq!(queued(&w)[0].script, None);
}

/// `AIMaster::DeliverNow` (0x006FCA11): the ended cooldown's event runs inside the call, on the target's own
/// script, and nothing waits on the queue.
#[test]
fn update_cooldowns_0x006fc7b0_delivers_the_ended_cooldown_at_once() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
    let mut scripts = Table::default().with("t", set_int(target, "heard", 1));
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    update_army_cooldowns(&mut f.game, 1.0);
    assert_eq!(local(f.game.world, target, "heard"), 1, "delivered inside the call");
    assert!(queued(f.game.world).is_empty(), "nothing waits on the queue");
}

/// The cooldown's script runs in place of the target's own (`RunEventScript` 0x00698960 takes the event's +0x2C).
#[test]
fn update_cooldowns_0x006fc7b0_runs_the_cooldowns_script_in_place_of_the_targets() {
    let (mut w, _, target) = army();
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 1.0, 7, 0, target, "named");
    let mut scripts = Table::default()
        .with("t", set_int(target, "own", 1))
        .with("named", set_int(target, "named", 1));
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    update_army_cooldowns(&mut f.game, 1.0);
    assert_eq!(local(f.game.world, target, "named"), 1);
    assert_eq!(local(f.game.world, target, "own"), 0);
}

/// 0x006FCA1B/0x006FC820: the list's size and entry are read again at each step, after the earlier slot's event has
/// run (`DeliverNow` 0x006FCA11), so an action that event's script takes off the list (state 0) keeps its time this
/// frame.
#[test]
fn update_cooldowns_0x006fc7b0_reads_the_list_again_after_each_event() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_state(2, 1);
    assert_eq!(w.plots().actions.shown, [1, 2, 0, 0, 0]);
    w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
    w.plots_mut().actions.set_plot_action_cooldown(2, 4.0, 7, 0, target, "");
    // SetPlotActionState(2, 0).
    #[rustfmt::skip]
    let hide = vec![
        Op::Const(I(0)),
        Op::Const(I(2)),
        Op::Action { command: crate::scripting::commands::names::SET_PLOT_ACTION_STATE, args: 2 },
    ];
    let mut scripts = Table::default().with("t", hide);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    update_army_cooldowns(&mut f.game, 1.0);
    assert_eq!(f.game.world.plots().actions.shown, [1, 0, 0, 0, 0]);
    assert_eq!(f.game.world.plots().actions.cooldowns[&1].remaining, 0.0);
    assert_eq!(
        f.game.world.plots().actions.cooldowns[&2].remaining,
        4.0,
        "off the list before its turn"
    );
}
