//! Explore-mode move clicks and their events.

use super::*;
use crate::scripting::commands::names::SET_LOCAL_INT;

/// A click's same point is ignored this long, the real clock's milliseconds (0x0076404A).
const REPEAT_WITHIN_MS: u32 = 1000;

/// A click this near the walk's goal orders nothing, metres (0x00AE7D70).
const SAME_DESTINATION: f32 = 0.1;

/// The training step a move click answers (0x0070CAAB).
const TRAINING_MOVE: i32 = 0x431;

/// A move click at `point` with the training mode waiting for 1073 and the tutorial's script marking the hero's
/// "moved": whether the tutorial's event ran.
fn click_tells_the_training(w: &mut World, point: Vec3) -> bool {
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;
    struct Tutorial(Arc<Script>);
    impl crate::scripting::events::Scripts for Tutorial {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| self.0.clone())
        }
    }
    let hero = w.hero();
    // "moved" declared at 0, as the hero's template declares its variables.
    crate::test_support::declare_ints(w, hero, &["moved"]);
    w.interface_mut().training_mode = 2;
    w.interface_mut().tutorials.waiting = Some(crate::gui::tutorials::Waiting {
        step: 1,
        kind: TRAINING_MOVE,
        event: None,
    });
    let mut scripts = Tutorial(Arc::new(Script::assemble(
        crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT,
        vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::String("moved".into())),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ],
    )));
    {
        let mut functions = commands(w);
        functions.game.scripts = Some(&mut scripts);
        move_click(&mut functions.game, point, None);
    }
    w.script_state(hero).unwrap().locals.ints.get("moved") == Some(&1)
}

/// The events a move click queued, as (kind, creator, target), in order (no scripts given: `order_received`'s event
/// waits on the queue).
fn click_events(w: &mut World, point: Vec3) -> Vec<(i32, u32, u32)> {
    w.take_due_for_test();
    move_click(&mut commands(w).game, point, None);
    w.take_due_for_test()
        .into_iter()
        .map(|(_, e)| (e.kind, e.creator, e.target))
        .collect()
}

/// A click in a world of one follower, all selected: the controlled creature's order, if any.
fn clicked(w: &mut World, point: Vec3) -> Option<(i32, Vec3, bool)> {
    let hero = w.hero();
    w.orders_mut(hero).unwrap().commands.clear();
    move_click(&mut commands(w).game, point, None);
    goal(w, hero)
}

/// When the player clicks a move within 1000 ms of the real clock of the steered creature's last kept point and under
/// 0.1 m from it on the ground, the steering shall immediately order nothing and keep nothing; the world's own clock,
/// which stands in a pause, plays no part. [MoveToPoint 0x00764020: GetTickCount 0x00764040, 0x0076404A, 0x0076406F]
#[test]
fn a_click_repeated_within_a_second_orders_nothing() {
    let p = Vec3::new(0.0, 10.0, 0.0);
    let q = Vec3::new(0.0, 10.2, 0.0);
    // (case, the second click's real time in ms, its point, whether it is ordered, the tick and point kept)
    let cases = [
        (
            "0.09 m off on the ground and 5 m up, within",
            REPEAT_WITHIN_MS - 10,
            Vec3::new(0.09, 10.0, 5.0),
            false,
            (0, p),
        ),
        ("0.2 m off, within", 500, q, true, (500, q)),
        (
            "the same point 1 s later",
            REPEAT_WITHIN_MS,
            p,
            true,
            (REPEAT_WITHIN_MS, p),
        ),
    ];
    for (case, now, at, ordered, kept) in cases {
        let (mut w, _) = group(1, BEHIND);
        let hero = w.hero();
        let ms = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let clock = ms.clone();
        w.slice_mut()
            .set_clock(move || clock.load(std::sync::atomic::Ordering::Relaxed) * 1000);
        assert!(clicked(&mut w, p).is_some(), "{case}: the first click");
        // The world's clock does not move: a pause.
        ms.store(i64::from(now), std::sync::atomic::Ordering::Relaxed);
        assert_eq!(clicked(&mut w, at).map(|g| g.1), ordered.then_some(at), "{case}");
        assert_eq!(
            w.part::<LastMoveOrder>(hero).map(|o| &o.0),
            Some(&LastOrder {
                tick: kept.0,
                point: kept.1
            }),
            "{case}"
        );
    }
    // A group move's repeat alike.
    let (mut w, f) = party(2, Vec3::new(0.0, -100.0, 0.0));
    group_move(&mut commands(&mut w).game, p, true, None);
    select_all(&mut w);
    group_move(&mut commands(&mut w).game, p, false, None);
    assert_eq!(goal(&w, f[1]), None);
}

/// When the player clicks a point for a creature newly controlled, the steering shall order the move though another
/// creature was sent to that point within the second: each creature's steering keeps its own last order.
/// [PlayerSteering::MoveToPoint 0x00764020: lastMoveTick and lastMovePoint are the steering's own, made 0 at
/// 0x00763650]
#[test]
fn a_click_repeats_only_the_same_creatures_last_order() {
    let p = Vec3::new(0.0, 10.0, 0.0);
    let (mut w, f) = group(1, BEHIND);
    w.slice_mut().set_clock(|| 0);
    assert!(clicked(&mut w, p).is_some(), "the hero's click");
    set_selection(&mut w, f[0], false);
    w.orders_mut(f[0]).unwrap().commands.clear();
    group_move(&mut commands(&mut w).game, p, true, None);
    assert_eq!(
        goal(&w, f[0]).map(|g| g.1),
        Some(p),
        "the other creature's first order to the same point"
    );
}

/// When the player clicks a move under 0.1 m in 3-D from the controlled creature's walk's goal, the steering shall
/// immediately order nothing and keep the point. [MoveToPoint 0x00764020: 0x00764108, 0x00764122]
#[test]
fn a_click_on_the_walks_goal_orders_nothing() {
    let end = Vec3::new(0.0, 10.0, 0.0);
    // (case, the click's point, whether it is ordered)
    let cases = [
        ("0.05 m off on each axis", Vec3::new(0.05, 10.0, 0.05), false),
        ("0.2 m above", Vec3::new(0.0, 10.0, SAME_DESTINATION * 2.0), true),
    ];
    for (case, at, ordered) in cases {
        let (mut w, _) = group(1, BEHIND);
        let hero = w.hero();
        walk_to(&mut w, hero, end, Vec2::new(0.0, 1.0));
        assert_eq!(clicked(&mut w, at).map(|g| g.1), ordered.then_some(at), "{case}");
        assert_eq!(
            w.part::<LastMoveOrder>(hero).map(|o| o.0.point),
            Some(at),
            "{case}: kept"
        );
    }
    // A group move alike, past the repeat's second.
    let (mut w, f) = group(1, Vec3::new(0.0, 2.0, 0.0));
    let hero = w.hero();
    w.clock_mut().now = 5.0;
    walk_to(&mut w, hero, end, Vec2::new(0.0, 1.0));
    group_move(&mut commands(&mut w).game, Vec3::new(0.05, 10.0, 0.0), true, None);
    assert_eq!(goal(&w, f[0]), None);
}

/// When a click orders a move, the steering shall immediately run the controlled creature and each mover, whatever the
/// run/walk toggle. [MoveToPoint 0x00764020: 0x00764131]
#[test]
fn a_click_runs_whatever_the_toggle() {
    let (mut w, f) = group(1, BEHIND);
    let hero = w.hero();
    w.party_state_mut().run = false;
    assert_eq!(clicked(&mut w, Vec3::new(0.0, 10.0, 0.0)).map(|g| g.2), Some(true));
    assert!(queued(&w, hero)[0].flag(FLAG_RUN));
    assert_eq!(goal(&w, f[0]).map(|g| g.2), Some(true));
}

/// When the act button is released, the explore mode shall immediately go on to the move only if a press armed it
/// since, the release disarming it; otherwise it plays the Click (row 3). [MoveCharacterToLocationMessage 0x0070C9A0,
/// PreMoveCharacterToLocationMessage 0x0070AAF0]
#[test]
fn a_release_moves_only_after_a_press() {
    // (case, the presses and disarms before the release, whether it goes on to the move)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut MovePressed), bool); 6] = [
        ("no press", |_| {}, false),
        ("a press", |p| { p.press(); }, true),
        ("a press, released once already", |p| { p.press(); assert!(p.release()); }, false),
        ("a press, then disarmed by the input context", |p| { p.press(); p.disarm(); }, false),
        (
            "two presses",
            |p| {
                p.press();
                assert!(p.armed());
                p.press();
            },
            true,
        ),
        (
            "a press after a disarm",
            |p| {
                p.press();
                p.disarm();
                p.press();
            },
            true,
        ),
    ];
    for (case, before, moves) in cases {
        let mut pressed = MovePressed::default();
        before(&mut pressed);
        assert_eq!(pressed.release(), moves, "{case}");
        assert!(!pressed.armed(), "{case}: disarmed after");
    }
    assert_eq!((CLICK_SOUND_INDEX, CLICK_SOUND), (3, "Click"));
    // Unwalkable ground is no move.
    let at = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(
        (move_destination(at, false), move_destination(at, true)),
        (None, Some(at))
    );
}

/// When a move click reaches a living controlled creature, the explore mode shall immediately give the steering's move,
/// then raise ORDER_RECEIVED from it, also for a click the steering drops. [MoveCharacterToLocationMessage 0x0070C9A0,
/// MoveTo 0x0070BE80]
#[test]
fn a_move_click_moves_then_tells_the_order() {
    use crate::gui::explore_actions::ORDER_RECEIVED;
    let p = Vec3::new(0.0, 10.0, 0.0);
    let (mut w, _) = group(1, BEHIND);
    let hero = w.hero();
    let received = (ORDER_RECEIVED, hero, OBJECT_INVALID);
    let events = click_events(&mut w, p);
    let c = queued(&w, hero)[0].clone();
    assert_eq!((c.kind, c.location.unwrap().position), (MOVE_TO_LOCATION, p));
    assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN));
    let kinds: Vec<i32> = events
        .iter()
        .filter(|e| e.1 == hero || e.2 == hero)
        .map(|e| e.0)
        .collect();
    let added = kinds
        .iter()
        .position(|&k| k == crate::game::commands::PLAYER_COMMAND_ADDED);
    let told = kinds.iter().position(|&k| k == ORDER_RECEIVED);
    assert!(
        added.is_some() && told.is_some() && added < told,
        "in this order: {kinds:?}"
    );
    assert!(events.contains(&received));
    w.orders_mut(hero).unwrap().commands.clear();
    w.orders_mut(hero).unwrap().current = None;
    let again = click_events(&mut w, p);
    assert_eq!(goal(&w, hero), None, "the repeat ordered nothing");
    assert_eq!(again, [received], "the order told all the same");
}

/// If the controlled creature is dead or there is none, then a move click shall never move anybody, raise
/// ORDER_RECEIVED or answer the training. [MoveCharacterToLocationMessage 0x0070C9A0, MoveTo 0x0070BE80]
#[test]
fn a_move_click_without_a_living_controlled_creature_does_nothing() {
    // (case, the setup)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut World)); 2] = [
        ("dead", |w| { let h = w.hero(); w.set_dead_for_test(h, true); }),
        ("none", |w| { w.party_state_mut().selection.put(&[]); }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = group(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        setup(&mut w);
        assert!(
            click_events(&mut w, Vec3::new(0.0, 10.0, 0.0)).is_empty(),
            "{case}: no event"
        );
        assert!(
            !click_tells_the_training(&mut w, Vec3::new(0.0, 12.0, 0.0)),
            "{case}: no training"
        );
        assert_eq!((goal(&w, hero), goal(&w, f[0])), (None, None), "{case}: nobody moved");
    }
}

/// When a move click reaches a living controlled creature, the explore mode shall immediately answer a training step
/// waiting for 1073, also for a click the steering drops. [MoveCharacterToLocationMessage 0x0070C9A0: 0x0070CAAB;
/// MoveToPoint 0x0076413D]
#[test]
fn a_move_click_answers_the_training() {
    let (mut w, f) = group(1, Vec3::new(0.0, 2.0, 0.0));
    let hero = w.hero();
    // An idle creature has no path goal (B+0x30 zero, 0x00A62F30): standing away from the origin, a click on its spot
    // moves it.
    let here = Vec3::new(3.0, 0.0, 0.0);
    put(&mut w, hero, here);
    assert!(click_tells_the_training(&mut w, here), "a click on its own spot");
    assert!(goal(&w, f[0]).is_some());
    w.orders_mut(hero).unwrap().commands.clear();
    assert!(
        click_tells_the_training(&mut w, here),
        "the same click, dropped by the steering"
    );
    assert!(
        w.orders(hero).unwrap().commands.is_empty(),
        "the repeat ordered nothing"
    );
    let at = move_destination(Vec3::new(0.0, 10.0, 0.0), true).unwrap();
    w.clock_mut().now = 5.0;
    assert!(click_tells_the_training(&mut w, at), "a click elsewhere");
    assert_eq!(goal(&w, hero).map(|g| g.1), Some(at));
}

#[test]
fn rekey_and_control_changes_keep_the_repeat_window_across_tick_wrap() {
    let (mut w, f) = group(1, BEHIND);
    let point = Vec3::new(0.0, 12.0, 0.0);
    w.slice_mut().set_clock(|| (i64::from(u32::MAX) - 499) * 1000);
    assert!(clicked(&mut w, point).is_some());
    let hero = w.hero();
    set_selection(&mut w, f[0], false);
    w.rekey(hero, hero + 100);
    assert!(w.part::<LastMoveOrder>(hero).is_none());
    set_selection(&mut w, hero + 100, false);
    w.slice_mut().set_clock(|| 499_000);
    assert_eq!(clicked(&mut w, point), None, "999 ms after the first click");
    w.slice_mut().set_clock(|| 500_000);
    assert!(clicked(&mut w, point).is_some(), "the exact second is accepted");
}

#[test]
fn an_inactive_follower_keeps_steering_history_off_area_and_across_pool_changes() {
    let (mut w, f) = group(1, BEHIND);
    let id = f[0];
    let hero = w.hero();
    w.slice_mut().set_clock(|| 10_000);
    set_selection(&mut w, id, false);
    let point = Vec3::new(2.0, 5.0, 1.0);
    group_move(&mut commands(&mut w).game, point, true, None);
    let kept = LastMoveOrder(LastOrder { tick: 10, point });
    assert_eq!(w.part::<LastMoveOrder>(id), Some(&kept));
    set_selection(&mut w, hero, false);
    set_follower_state(&mut w, id, AVAILABLE);
    let other = w.add(ObjectType::Area, "other", "", w.module(), Vec3::ZERO);
    w.put_in_area(id, other);
    w.activity_mut(id).unwrap().active = false;
    assert!(pool(&w).contains(&id) && !members(&w).contains(&id));
    crate::world::transition::drop_area_list(&mut w, &[other]);
    assert_eq!(w.part::<LastMoveOrder>(id), Some(&kept));
    w.put_in_area(id, w.place(hero).unwrap().area);
    set_follower_state(&mut w, id, 0);
    assert!(!pool(&w).contains(&id));
    set_follower_state(&mut w, id, ACTIVE);
    assert!(members(&w).contains(&id));
    assert_eq!(w.part::<LastMoveOrder>(id), Some(&kept));
    w.destroy(id).unwrap();
    let area = w.place(hero).unwrap().area;
    assert_eq!(w.add_as(Some(id), ObjectType::Creature, "", "", area, BEHIND), id);
    assert!(w.part::<LastMoveOrder>(id).is_none());
}

#[test]
fn steering_history_is_replaced_with_the_incoming_objects() {
    let (mut w, _) = group(1, BEHIND);
    let hero = w.hero();
    w.slice_mut().set_clock(|| 0);
    assert!(clicked(&mut w, Vec3::Y).is_some());
    let mut ecs = bevy_ecs::world::World::new();
    let live = w.move_into(&mut ecs);
    assert_eq!(clicked(live, Vec3::Y), None);
    let (mut next, _) = group(1, BEHIND);
    next.slice_mut().set_clock(|| 0);
    assert!(clicked(&mut next, Vec3::X).is_some());
    live.unload_module(next);
    assert_eq!(live.part::<LastMoveOrder>(hero).unwrap().0.point, Vec3::X);
    assert_eq!(clicked(live, Vec3::X), None);
    assert!(clicked(live, Vec3::Y).is_some());
}
