//! How a creature's update starts and ends execute-effect commands.

use super::*;
use crate::game::commands::SUCCESSFUL;
use crate::game::effects::animation::{
    death_hold, end_execute_effect, executing_effect, shows_an_effect, start_execute_effect,
};

/// What a creature has as its update runs.
#[derive(Clone, Copy)]
enum Before {
    NoEffect,
    /// A valid top, no command.
    ValidTop,
    /// Its only effect a scripted type with no animation: no top.
    UnrankedOnly,
    /// Its top made invalid.
    InvalidTop,
    /// A valid top and its 32 under way.
    ExecuteEffectUnderWay,
    /// A valid top, a wait under way and its 32 queued behind two waits.
    ExecuteEffectQueuedBehind,
    /// A valid top, a wait under way and one queued.
    WaitsOnly,
}

/// When a creature's update runs, the execute-effect sub-action shall immediately queue an execute-effect command for a
/// valid top effect it has none current or queued for, and none otherwise. [CCCreature::Update 0x006BE4B0, 0x006BE6FF
/// to 0x006BE720; CCObject::HasCommandOfType 0x0073C650]
#[test]
fn a_creatures_update_queues_execute_effect_for_a_valid_top_with_none() {
    struct Case {
        case: &'static str,
        before: Before,
        queues: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 7] = [
        Case { case: "no effect", before: Before::NoEffect, queues: false },
        Case { case: "a valid top and no command", before: Before::ValidTop, queues: true },
        Case { case: "an effect with no animation is no top", before: Before::UnrankedOnly, queues: false },
        Case { case: "an invalid top", before: Before::InvalidTop, queues: false },
        Case { case: "its 32 under way", before: Before::ExecuteEffectUnderWay, queues: false },
        Case { case: "its 32 queued anywhere", before: Before::ExecuteEffectQueuedBehind, queues: false },
        Case { case: "other commands only", before: Before::WaitsOnly, queues: true },
    ];
    for Case { case, before, queues } in cases {
        let mut w = world_with_commands();
        let c = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        let top = ranked(1, 250, 997);
        match before {
            Before::NoEffect => {}
            Before::ValidTop => w.effects_mut(c).unwrap().push(top),
            Before::UnrankedOnly => w.effects_mut(c).unwrap().push(ranked(1, 0, 997)),
            Before::InvalidTop => w.effects_mut(c).unwrap().push(EffectData { invalid: true, ..top }),
            Before::ExecuteEffectUnderWay => {
                w.effects_mut(c).unwrap().push(top);
                w.orders_mut(c).unwrap().current = Some(command(EXECUTE_EFFECT));
            }
            Before::ExecuteEffectQueuedBehind => {
                w.effects_mut(c).unwrap().push(top);
                let o = w.orders_mut(c).unwrap();
                o.current = Some(command(WAIT));
                o.commands = [WAIT, WAIT, EXECUTE_EFFECT].into_iter().map(command).collect();
            }
            Before::WaitsOnly => {
                w.effects_mut(c).unwrap().push(top);
                let o = w.orders_mut(c).unwrap();
                o.current = Some(command(WAIT));
                o.commands.push_back(command(WAIT));
            }
        }
        let queue_before = queue_kinds(&w, c);
        assert_eq!(update_execute_effect(&mut w, c), queues, "{case}");
        if queues {
            assert_eq!(execute_effects(&w, c), 1, "{case}");
            assert!(!update_execute_effect(&mut w, c), "{case}: none at the next update");
        } else {
            assert_eq!(queue_kinds(&w, c), queue_before, "{case}: the queue as it was");
        }
    }
    // Through a script's apply: the apply queued one, so the update queues none; ended, it comes back.
    let mut w = world_with_commands();
    let c = drawn(&mut w, "keeper");
    apply_by(&mut w, Some(&overwhelm_rows()), c, c, STUN, DURATION_TEMPORARY, 4.0);
    assert!(!update_execute_effect(&mut w, c), "the apply's own is queued");
    w.start_next(c, &crate::game::NoTables);
    w.orders_mut(c).unwrap().current = None;
    w.add_command(c, command(WAIT));
    assert!(
        update_execute_effect(&mut w, c),
        "ended under its standing effect, it comes back"
    );
    assert!(
        w.orders(c).unwrap().commands.len() == 1 && w.orders(c).unwrap().commands[0].is_static,
        "the wait dropped by the add behaviour's clear"
    );
}

/// While a creature's execute-effect command is under way, the execute-effect sub-action shall never begin another at
/// the creature's update or step. [CCCreature::Update 0x006BE714; CCObject::StepCommands 0x0073D320; #240]
#[test]
fn a_32_under_way_is_begun_once() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    // The hero in the area: the creature is at an AI level, so its update runs.
    let hero = w.hero();
    w.put_in_area(hero, area);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.effects_mut(c).unwrap().push(ranked(1, 250, 997));
    assert!(
        start_execute_effect(&mut w, c, &ANIM_ROWS, None),
        "begun at the first update"
    );
    for step in 1..=5 {
        assert!(executing_effect(&w, c), "under way at step {step}");
        assert!(
            !start_execute_effect(&mut w, c, &ANIM_ROWS, None),
            "not begun again at step {step}"
        );
    }
    assert!(commands_of(&w, c).is_empty());
}

/// When the execute-effect sub-action finds no effect of rank above 0 listed, the execute-effect sub-action shall end
/// the command at its next step with COMMAND_COMPLETE (32, success). [CSSubActionHandler::ExecuteEffect 0x007AAC10,
/// 0x007AACB7; Commands::ExecuteEffectEnd 0x00747250; Commands::EndShared 0x00746900]
#[test]
fn the_execute_effect_ends_in_success_once_no_effect_is_left_to_show() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.add_command(
        c,
        CommandData {
            is_static: true,
            ..command(EXECUTE_EFFECT)
        },
    );
    w.effects_mut(c).unwrap().push(EffectData {
        kind: STUN,
        ..ranked(1, 271, 1)
    });
    start_execute_effect(&mut w, c, &ANIM_ROWS, None);
    assert!(executing_effect(&w, c) && shows_an_effect(&w, c));
    // Ended under its standing effect, the 32 comes back on the next update.
    w.complete(&crate::game::NoTables, c, CLEARED);
    start_execute_effect(&mut w, c, &ANIM_ROWS, None);
    assert!(executing_effect(&w, c), "back at the next update");
    while w.next_given_to().is_some() {}
    w.effects_mut(c).unwrap().clear();
    w.effects_mut(c).unwrap().push(ranked(2, 250, 997));
    assert!(shows_an_effect(&w, c), "a feign death holds the 32");
    w.effects_mut(c).unwrap().clear();
    assert!(!shows_an_effect(&w, c), "nothing left to show");
    end_execute_effect(&mut w, &crate::game::NoTables, c);
    assert!(
        w.finished(c) && !executing_effect(&w, c),
        "finished, current until the next step"
    );
    assert!(w.next_given_to().is_none(), "no event before the next step");
    w.advance_step(&crate::game::NoTables);
    assert!(w.orders(c).unwrap().current.is_none());
    assert_eq!(
        w.orders(c).unwrap().previous.as_ref().map(|p| p.kind),
        Some(EXECUTE_EFFECT)
    );
    let (_, q) = w.next_given_to().unwrap();
    assert_eq!(q.event.kind, COMMAND_COMPLETE);
    assert_eq!(q.event.data.ints()[..2], [EXECUTE_EFFECT, SUCCESSFUL]);
    // Only a 32 under way is ended: a wait first is not the 32's to begin, nor its end's to end.
    w.add_command(c, command(WAIT));
    start_execute_effect(&mut w, c, &ANIM_ROWS, None);
    assert!(current_of(&w, c).is_none(), "a wait first is not begun");
    w.start_next(c, &crate::game::NoTables);
    end_execute_effect(&mut w, &crate::game::NoTables, c);
    let current = current_of(&w, c).map(|p| p.kind);
    assert_eq!(current, Some(WAIT), "a wait is not ended");
}

/// One case of the death's hold: whether a death is the top, the animation playing, and whether the health is set to 0.
struct HoldCase {
    case: &'static str,
    death_top: bool,
    playing: i32,
    put_to_death: bool,
}

/// When a creature's update finds a valid death top while its health is above 0 and it plays a looping row other than
/// the pause, the execute-effect sub-action shall immediately set its health to 0. [CCCreature::Update 0x006BE725 to
/// 0x006BE76F: 0x006BE730, 0x006BE740, 0x006BE749, 0x006BE75F; SetCurrentHealth 0x006A7DD0]
#[test]
fn a_living_creature_under_a_death_top_is_put_to_death_at_its_update() {
    #[rustfmt::skip]
    let cases = [
        HoldCase { case: "playing the pause", death_top: true, playing: PAUSE_ROW, put_to_death: false },
        HoldCase { case: "playing a one-shot", death_top: true, playing: ONE_SHOT_ROW, put_to_death: false },
        HoldCase { case: "playing a loop", death_top: true, playing: LOOP_ROW, put_to_death: true },
        HoldCase { case: "a loop with no death on top", death_top: false, playing: LOOP_ROW, put_to_death: false },
    ];
    for HoldCase {
        case,
        death_top,
        playing,
        put_to_death,
    } in cases
    {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        let mut e = EffectData {
            kind: STUN,
            ..ranked(1, 271, 1)
        };
        if death_top {
            e.duration_type = DURATION_DEATH;
        }
        w.effects_mut(c).unwrap().push(e);
        assert_eq!(death_hold(&mut w, c, &ANIM_ROWS, Some(playing)), put_to_death, "{case}");
        assert_eq!(w.creature_dead(c), put_to_death, "{case}");
    }
}

/// ExecuteEffect (0x007AB6E0..0x007AB71C) can replace its way out with 0x107 during the next two
/// creature updates. PlayClipOnce (0x007A5E80) then waits for the new step, including across a save.
#[test]
fn a_sync_exit_rechecks_the_pair_twice_and_finishes_on_its_own_step() {
    use crate::animation::{play::Played, playing::PlayingRows, sync_align};
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    use crate::game::commands::{SUBACTION_EXECUTE_EFFECT, Subaction};

    struct Rows;
    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (column == "TransitionTo" && row == 148).then_some(152)
        }
        fn animation_step_length(&self, _: &World, _: u32, row: i32) -> i32 {
            if row == 0x107 { 250 } else { 500 }
        }
    }

    // Eight owner ticks per second. A stop at tick three is already outside the window.
    for (stop_at, finished_at) in [(0, 2), (1, 3), (2, 4), (3, 4)] {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        w.set_dead_for_test(c, false);
        let mut rows = PlayingRows::default();
        rows.play(148, None);
        let body = w.entity_of(c).unwrap();
        w.ecs_mut().entity_mut(body).insert(rows);
        let mut step = Subaction {
            kind: SUBACTION_EXECUTE_EFFECT,
            ..Default::default()
        };
        step.data.set_int(0, KNOCKDOWN);
        step.data.set_flag(3, 1);
        w.restore_commands(c, Some(command(EXECUTE_EFFECT)), vec![], Some(vec![step]));
        w.sync_align_mut(c).unwrap().record_mut().rate = 1.0;
        let mut host = Bare::default();
        for tick in 0..=finished_at {
            if tick == stop_at {
                sync_align::set_rate(&mut w, c, 0.0);
            }
            if stop_at == 1 && tick >= 2 {
                crate::game::carry_out::step_object_commands(
                    &mut crate::game::Game::new(&mut w, &Rows, None),
                    c,
                    125.0,
                );
            } else {
                step_with_tables(&mut w, &mut host, c, tick as f32 / 8.0, Some(&Rows));
            }
            assert_eq!(w.finished(c), tick == finished_at, "stop {stop_at}, tick {tick}");
            if tick == 1 {
                let orders = w.orders(c).unwrap();
                let steps = orders.sub_actions.saved(orders.current.as_ref().unwrap());
                assert_eq!(steps[0].elapsed_ms, 125);
                assert!(steps[0].data.is_flag_set(0));
                w.restore_commands(c, Some(command(EXECUTE_EFFECT)), vec![], Some(steps));
            }
        }
        let played: Vec<_> = w.told_iter::<Played>().map(|p| p.row).collect();
        let expected: &[i32] = match stop_at {
            0 => &[0x107],
            1 | 2 => &[152, 0x107],
            _ => &[152],
        };
        assert_eq!(played, expected, "stop {stop_at}");
    }
}

/// An instant clip above the listed top is played exactly once and held for its step, regardless
/// of the lower-priority effect (ExecuteEffect 0x007AB5D8, PlayClipOnce 0x007A5E80).
#[test]
fn an_instant_effect_above_the_listed_pose_plays_once_to_its_deadline() {
    use crate::animation::play::Played;
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    struct Clip;
    impl crate::world::game::Data for Clip {
        fn animation_step_length(&self, _: &World, _: u32, _: i32) -> i32 {
            250
        }
    }
    let mut w = World::default();
    let c = drawn(&mut w, "");
    w.set_dead_for_test(c, false);
    w.effects_mut(c).unwrap().push(ranked(1, LOOP_ROW, 1));
    let mut instant = command(EXECUTE_EFFECT);
    instant.ints = vec![0, ONE_SHOT_ROW, 2];
    instant.objects = vec![u32::MAX, w.hero()];
    w.add_command(c, instant);
    let mut host = Bare::default();
    for tick in 0..=2 {
        step_with_tables(&mut w, &mut host, c, tick as f32 / 8.0, Some(&Clip));
        assert_eq!(w.finished(c), tick == 2);
        if tick == 1 {
            let (queued, current, steps) = w.saved_commands(c, &|id, _| {
                crate::game::effects::animation::executing_effect_subactions(&w, id)
            });
            w.load_commands(c, current.as_ref(), &queued, steps);
        }
    }
    assert_eq!(
        w.told_iter::<Played>().map(|p| p.row).collect::<Vec<_>>(),
        [ONE_SHOT_ROW]
    );
}
