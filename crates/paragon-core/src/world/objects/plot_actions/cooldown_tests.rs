use super::test_support::{actions, army, local, run_action};
use crate::game::Game;
use crate::scripting::machine::Op;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
use crate::world::objects::plot_actions::cooldowns::update_army_cooldowns;
use crate::world::objects::plot_actions::{Cooldown, PlotActions};
use std::collections::HashMap;

/// ForScript_SetPlotActionCooldown (0x006FCF40) rejects unknown actions and negative
/// times, even when a previous cooldown is still running.
#[test]
fn invalid_cooldowns_neither_start_nor_replace_a_timer() {
    for (id, seconds) in [(9, 5.0), (1, -1.0), (1, -0.5)] {
        let mut a = actions();
        a.set_plot_action_cooldown(id, seconds, 7, 0, 0, "");
        assert!(a.table.iter().all(|i| i.cooldown.is_none()));
        a.set_plot_action_cooldown(1, 5.0, 7, 1, 2, "s");
        let before = a.table.clone();
        a.set_plot_action_cooldown(id, seconds, 8, 3, 4, "t");
        assert_eq!(a.table, before);
    }
}

/// 0x006FCF40 starts at 100% even for a zero-duration timer.
#[test]
fn cooldown_starts_full_with_the_specified_event() {
    for (id, seconds) in [(1, 5.0), (2, 0.0)] {
        let mut a = PlotActions::default();
        a.load_table([(1, 1), (2, 1), (1, 2)]);
        a.set_plot_action_cooldown(id, seconds, 1001, 11, 12, "named");
        let c = &a.cooldown_of(id);
        assert_eq!((c.total, c.remaining, c.percent), (seconds, seconds, 1.0));
        assert_eq!(
            (c.event, c.caller, c.target, c.script.as_str()),
            (1001, 11, 12, "named")
        );
    }
}

/// A second call overwrites the whole cooldown, one still running too.
#[test]
fn set_plot_action_cooldown_0x006fcf40_a_second_call_starts_it_again() {
    let (mut w, _, target) = army();
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 4.0, 7, 1, target, "a");
    update_army_cooldowns(&mut Game::bare(&mut w), 1.0);
    assert_eq!(w.plots().actions.cooldown_of(1).remaining, 3.0);
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(1, 10.0, 8, 2, target + 1, "");
    assert_eq!(
        w.plots().actions.cooldown_of(1).clone(),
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

/// FindArmyInfoById (0x006FCA50) selects the last ArmyInfo. SetPlotActionState
/// (0x006FD150) and SetPlotActionCooldown (0x006FCF40) change that row alone, so only
/// the second set can display the cooldown when SetPlotActionSet (0x006FDB40) rebuilds it.
#[test]
fn only_the_last_matching_action_can_show_the_cooldown() {
    let mut a = PlotActions::default();
    a.load_table([(1, 1), (2, 1), (1, 2)]);
    a.set_state(1, 1);
    a.set_plot_action_cooldown(1, 5.0, 7, 0, 0, "");
    a.set_set(2);
    let view = crate::gui::panels::army::ArmyView::of(&a);
    assert_eq!((view.slots[0].id, view.slots[0].cooldown_time), (1, 5.0));
    a.set_set(1);
    assert_eq!(a.shown_ids(), [0; 5]);
}

/// SETPLOTACTIONCOOLDOWN (0x00665B20) takes the caller from the VM. With four
/// arguments the next stack cell stays put and the script defaults to empty.
#[test]
fn cooldown_command_pops_only_the_supplied_arguments_and_uses_the_script_caller() {
    for (id, time, event, argc, name, script, left) in [
        (1, 5.0, 1001, 5, "named", "named", vec![]),
        (1, 5.0, 7, 4, "below", "", vec![S("below".into())]),
        (2, 3.0, 7, 5, "", "", vec![]),
    ] {
        let (mut w, hero, target) = army();
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
            &[I(id), F(time), I(event), O(target), S(name.into())],
            argc,
        );
        assert_eq!(stack, left);
        let c = &w.plots().actions.cooldown_of(id);
        assert_eq!((c.caller, c.target, c.event, c.total), (hero, target, event, time));
        assert_eq!(c.script, script);
    }
}

/// SETPLOTACTIONCOOLDOWN (0x00665B20) stops at the first bad pop. No
/// argument failure may replace an existing timer or create a new one.
#[test]
fn bad_cooldown_arguments_abort_before_the_action_changes() {
    for (index, bad) in [(0, I(0)), (1, F(1.0)), (2, F(7.0)), (3, I(5)), (4, F(1.0))] {
        let (mut w, _, target) = army();
        let mut pushed = [S("named".into()), O(target), I(7), F(5.0), I(1)];
        pushed[index] = bad;
        for running in [false, true] {
            if running {
                w.plots_mut()
                    .actions
                    .set_plot_action_cooldown(1, 2.0, 8, 0, target, "t");
            }
            let before = w.plots().actions.table.clone();
            let (ok, stack) = run_action(
                &mut w,
                crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
                5,
                &pushed,
                None,
            );
            assert!(!ok && stack.is_empty(), "{pushed:?}");
            assert_eq!(w.plots().actions.table, before);
        }
    }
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
/// 0x006FC809: with no controlled creature nothing loses time and nothing is sent.
#[test]
fn cooldown_requires_play_control_and_a_shown_set() {
    for (paused, controlled, set) in [(true, true, 1), (false, false, 1), (false, true, 0)] {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        w.set_paused(paused, false);
        if !controlled {
            w.party_state_mut().selection.put(&[]);
        }
        w.plots_mut().actions.set_set(set);
        update_army_cooldowns(&mut Game::bare(&mut w), 2.0);
        let c = &w.plots().actions.cooldown_of(1);
        assert_eq!((c.remaining, c.percent), (1.0, 1.0), "{paused} {controlled} {set}");
        assert!(w.given_events().is_empty());
    }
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
    update_army_cooldowns(&mut Game::bare(&mut w), 1.0);
    assert_eq!(w.plots().actions.cooldown_of(1).remaining, 3.0);
    assert_eq!(w.plots().actions.cooldown_of(2).remaining, 4.0, "state 0: not shown");
    assert_eq!(w.plots().actions.cooldown_of(3).remaining, 4.0, "set 2: not shown");
    assert_eq!(w.plots().actions.cooldown_of(3).percent, 1.0);
}

/// UpdateCooldowns (0x006FC7B0) clamps the remaining time to zero and sends one
/// event when a positive timer expires, whether the frame hits or passes zero.
#[test]
fn cooldown_time_fraction_and_event_count_through_expiry() {
    for (total, dt, remaining, percent, events, last_dt) in [
        (1.0, 1.0, 0.0, 0.0, 1, 1.0),
        (2.0, 1.0, 1.0, 0.5, 0, 1.0),
        (4.0, 1.5, 2.5, 0.625, 0, 10.0),
        (4.0, 1.0, 3.0, 0.75, 0, 5.0),
    ] {
        let (mut w, _, target) = army();
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, total, 7, 0, target, "");
        update_army_cooldowns(&mut Game::bare(&mut w), dt);
        let c = &w.plots().actions.cooldown_of(1);
        assert_eq!((c.remaining, c.percent), (remaining, percent));
        assert_eq!(w.given_events().len(), events);
        update_army_cooldowns(&mut Game::bare(&mut w), last_dt);
        let c = &w.plots().actions.cooldown_of(1);
        assert_eq!((c.remaining, c.percent), (0.0, 0.0));
        assert_eq!(w.given_events().len(), 1);
    }
}

/// UpdateCooldowns (0x006FC7B0) sends the selected action to the target on
/// behalf of the controlled creature. A script override goes into ownScript,
/// leaving the event's string arguments empty (0x006FC9DC..0x006FCA11).
#[test]
fn expiry_sends_the_action_to_the_target_with_the_optional_script() {
    for (kind, name, script) in [(1001, "", None), (7, "named", Some("named")), (7, "", None)] {
        let (mut w, hero, target) = army();
        let caller = target + 100;
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 1.0, kind, caller, target, name);
        update_army_cooldowns(&mut Game::bare(&mut w), 1.0);
        assert!(w.pending_events().is_empty());
        let pending = w.given_events();
        assert_eq!(pending.len(), 1);
        let (to, q) = &pending[0];
        assert_eq!(*to, target);
        assert_eq!(q.event.kind, kind);
        assert_eq!(q.event.creator, hero);
        assert_eq!(q.event.data.ints(), [1]);
        assert_eq!(q.event.target, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(q.script.as_deref(), script);
        assert!(q.event.data.strings().is_empty());
    }
}

/// DeliverNow (0x006FCA11) runs the target script immediately unless the event
/// supplies a replacement (RunEventScript 0x00698960).
#[test]
fn expiry_runs_exactly_the_selected_script_during_update() {
    for (name, own, named) in [("", 1, 0), ("named", 0, 1)] {
        let (mut w, _, target) = army();
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 1.0, 7, 0, target, name);
        let mut scripts = Table::default()
            .with("t", set_int(target, "own", 1))
            .with("named", set_int(target, "named", 1));
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        update_army_cooldowns(&mut f.game, 1.0);
        assert_eq!(local(f.game.world, target, "named"), named);
        assert_eq!(local(f.game.world, target, "own"), own);
        assert!(f.game.world.given_events().is_empty());
    }
}

/// 0x006FCA1B/0x006FC820: the list's size and entry are read again at each step, after the earlier slot's event has
/// run (`DeliverNow` 0x006FCA11), so an action that event's script takes off the list (state 0) keeps its time this
/// frame.
#[test]
fn update_cooldowns_0x006fc7b0_reads_the_list_again_after_each_event() {
    let (mut w, _, target) = army();
    w.plots_mut().actions.set_state(2, 1);
    assert_eq!(w.plots().actions.shown_ids(), [1, 2, 0, 0, 0]);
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
    assert_eq!(f.game.world.plots().actions.shown_ids(), [1, 0, 0, 0, 0]);
    assert_eq!(f.game.world.plots().actions.cooldown_of(1).remaining, 0.0);
    assert_eq!(
        f.game.world.plots().actions.cooldown_of(2).remaining,
        4.0,
        "off the list before its turn"
    );
}
