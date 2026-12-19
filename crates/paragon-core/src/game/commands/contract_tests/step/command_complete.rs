use super::*;
use crate::game::commands::PATH_ACTION_REQUIRED;
use crate::scripting::events::{Queued, end_finished_command};

/// The one COMMAND_COMPLETE given since the last look.
fn the_complete(w: &mut World) -> EventData {
    let mut all: Vec<Queued> = std::iter::from_fn(|| w.next_given())
        .filter(|q| q.event.kind == COMMAND_COMPLETE)
        .collect();
    assert_eq!(all.len(), 1, "one COMMAND_COMPLETE");
    all.remove(0).event
}

/// When a command ends with its signal set, the command's end shall immediately give the owner's script
/// COMMAND_COMPLETE (36): creator and object 0 the owner, object 1 the command's object 0, ints its type and result.
/// [SendCommandComplete 0x00743DD0: 0x00743E57, 0x00743E63, 0x00743E74, 0x00743E27, 0x00743E85, 0x00743E99]
#[test]
fn command_complete_names_the_owner_the_commands_object_its_type_and_its_result() {
    /// Fixture: an ability id.
    const ABILITY: i32 = 10_001;
    /// (case, the command's type, its ints, whether its object 0 is the target, the result, object 1, int 2)
    struct Case(&'static str, i32, &'static [i32], bool, i32, bool, i32);
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case("a wait with no object: object 1 is -1", WAIT, &[], false, FAILURE, false, 0),
        Case("a command's object 0 is object 1", WAIT, &[], true, FAILURE, true, 0),
        Case("an attack names its target", ATTACK, &[0], true, FAILED, true, 0),
        Case("a cleared command carries -2", ATTACK, &[0], true, CLEARED, true, 0),
        Case("a UseAbility's int 2 is its ability", USE_ABILITY, &[ABILITY], true, FAILURE, true, ABILITY),
        Case("another type's int 0 is no int 2", WAIT, &[ABILITY], false, FAILURE, false, 0),
    ];
    for Case(case, kind, ints, aimed, result, object_1, int_2) in CASES {
        let (mut w, area, c) = owner();
        let t = creature(&mut w, area, 0, Vec3::X);
        let command = CommandData {
            kind,
            ints: ints.to_vec(),
            objects: if aimed { vec![t, c] } else { vec![] },
            ..CommandData::default()
        };
        let _ = completes(&mut w, c);
        if result == CLEARED {
            begin(&mut w, c, command);
            w.clear_all_commands(&NoTables, c);
        } else {
            failed(&mut w, c, command, result);
        }
        let e = the_complete(&mut w);
        assert_eq!(
            (e.kind, e.creator, e.target),
            (COMMAND_COMPLETE, c, OBJECT_INVALID),
            "{case}"
        );
        let object = |i: usize| e.data.objects().get(i).copied().unwrap_or(OBJECT_INVALID);
        let int = |i: usize| e.data.ints().get(i).copied().unwrap_or(0);
        assert_eq!(object(0), c, "{case}");
        assert_eq!(object(1), if object_1 { t } else { OBJECT_INVALID }, "{case}");
        assert_eq!((int(0), int(1), int(2)), (kind, result, int_2), "{case}");
    }
    // The same through the stage: a success at the next step's head, objects [owner, target] and no object 2, which
    // only a -9 sets (the `JNZ` at 0x00743ECB).
    let (mut w, area, c) = owner();
    let t = w.add(ObjectType::Creature, "t", "t", area, Vec3::X);
    w.add_command(
        c,
        CommandData {
            kind: ATTACK,
            ints: vec![0],
            objects: vec![t],
            ..CommandData::default()
        },
    );
    let _ = w.take_due_for_test();
    w.start_next(c, &NoTables);
    w.complete(&NoTables, c, SUCCESSFUL);
    w.advance_step(&NoTables);
    assert_eq!(the_complete(&mut w).data.objects(), [c, t], "a success's event");
}

/// If a creature's command ends with -9, then the command's end shall immediately give COMMAND_COMPLETE the path's
/// blocker as object 2. [SendCommandComplete 0x00743DD0: 0x00743EC3, 0x00743ED8, SetObject(2, PathBlocker) 0x00743EE8]
#[test]
fn command_complete_names_the_blocker_of_a_creatures_minus_nine() {
    // (case, whether the owner is a creature, the result, whether object 2 is the blocker)
    const CASES: [(&str, bool, i32, bool); 3] = [
        ("a creature's -9 names the blocker", true, PATH_ACTION_REQUIRED, true),
        ("a creature's other failure names none", true, FAILURE, false),
        ("a placeable's -9 names none", false, PATH_ACTION_REQUIRED, false),
    ];
    for (case, is_creature, result, named) in CASES {
        let (mut w, area, c) = owner();
        let blocker = w.add(ObjectType::Placeable, "door", "door", area, Vec3::new(2.0, 0.0, 0.0));
        // The blocker the creature's path search found (`PathBlocker` 0x006A7E10); a placeable has no path search.
        w.insert_path_blocker(c, blocker);
        let o = if is_creature { c } else { placeable(&mut w, area) };
        let _ = completes(&mut w, o);
        failed(&mut w, o, of(WAIT), result);
        let e = the_complete(&mut w);
        assert_eq!(e.data.ints()[1], result, "{case}");
        assert_eq!(
            e.data.objects().get(2).copied().unwrap_or(OBJECT_INVALID),
            if named { blocker } else { OBJECT_INVALID },
            "{case}"
        );
    }
}

/// Whenever COMMAND_COMPLETE's script runs, GetPreviousCommand shall answer the ended command and GetCurrentCommand
/// none. [EndShared 0x00746900 empties the current slot and calls SetPreviousCommand before SendCommandComplete
/// 0x00743DD0]
#[test]
fn during_command_complete_the_ended_command_is_the_previous_one_and_none_is_current() {
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let (wait, turn) = (s.wait(c, 0.1), s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0));
    s.give(c, &wait);
    s.give(c, &turn);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1);
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (WAIT, SUCCESSFUL));
    assert_eq!((s.seen(c, "cur"), s.seen(c, "prev")), (0, WAIT));
    assert_eq!(s.seen(c, "queued"), 1, "the next command not yet started");
}

/// If a command was queued with its signal clear, then its end shall never send COMMAND_COMPLETE, however it ends.
/// [EndShared 0x00746900: CMP [EBX + 0x8], 0 at 0x007469EA; QueueNewCommand 0x0073D000 writes the word, 0x0073D03A]
#[test]
fn a_command_with_its_signal_clear_sends_no_command_complete() {
    // (case, the signal clear, how it ends: None at its next step's head, else a failure or a clear)
    const CASES: [(&str, bool, Option<i32>); 5] = [
        ("a silent wait run out", true, None),
        ("a silent wait failing", true, Some(FAILURE)),
        ("a silent wait cleared", true, Some(CLEARED)),
        ("a signalled wait failing sends one", false, Some(FAILURE)),
        ("a signalled wait cleared sends one", false, Some(CLEARED)),
    ];
    for (case, silent, by) in CASES {
        let (mut s, c) = alone();
        s.w.add_command(c, CommandData { silent, ..wait_of(0.1) });
        match by {
            None => s.frames(4),
            Some(CLEARED) => {
                s.frame(FRAME_MS);
                s.w.clear_all_commands(&NoTables, c);
            }
            Some(result) => {
                s.frame(FRAME_MS);
                s.w.complete(&NoTables, c, result);
            }
        }
        assert_eq!(
            (s.current(c), s.previous(c)),
            (0, WAIT),
            "{case}: the previous command all the same"
        );
        let sent = s.queued().iter().filter(|(_, e)| e.kind == COMMAND_COMPLETE).count();
        assert_eq!(sent, usize::from(!silent), "{case}");
    }
    assert!(
        !CommandData::default().silent,
        "a script's command signals (the constructor's 1, 0x00741F1D)"
    );
}

/// When the engine queues its idle commands, the engine shall queue them with the signal clear: the idle twitch's
/// animations and the draw or sheathe of entering, leaving or rechecking combat. [QueueNewCommand 0x0073D000 with a
/// last argument of 0 at 0x006AB838, 0x006AB8C5, 0x006A865E, 0x006ABB0F, 0x006ABD15]
#[test]
fn the_engines_idle_commands_are_queued_silent() {
    let twitch = crate::animation::idle_twitch::queued_commands(true, crate::animation::idle_twitch::TWITCH_FIRST);
    assert_eq!(
        twitch.iter().map(|c| (c.kind, c.silent)).collect::<Vec<_>>(),
        [(PLAY_ANIMATION, true), (PLAY_ANIMATION, true)],
        "the twitch's two animations"
    );
    for fighting in [true, false] {
        let c = crate::game::combat::combat_state::weapon_command(fighting, || 0);
        assert_eq!((c.kind, c.silent), (SHEATHING, true), "entering combat {fighting}");
    }
    let (mut w, _, c) = owner();
    w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
    assert_eq!(
        crate::world::creature::drawn_weapons::recheck_weapons_drawn(&mut w, c, false),
        crate::world::creature::drawn_weapons::Recheck::Queued
    );
    let queued = w.orders(c).unwrap().commands.back().cloned().unwrap();
    assert_eq!((queued.kind, queued.silent), (SHEATHING, true), "the recheck's draw");
    let _ = completes(&mut w, c);
    w.start_next(c, &NoTables);
    w.clear_all_commands(&NoTables, c);
    assert!(completes(&mut w, c).is_empty(), "its clear sends nothing");
}

/// When the owner's step ends a command (its success at the head or a failure), the command's end shall immediately run
/// its COMMAND_COMPLETE on the owner's script, inside the step. [SendCommandComplete 0x00743DD0: +0x4C 1 at 0x00743EED,
/// RunEventScript at 0x00743EFA; StepCommands 0x0073D377, 0x0073D436]
#[test]
fn a_steps_end_runs_command_complete_inside_the_step() {
    // A success at the head (the recorder's count is set before the step returns).
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0);
    s.frame(100.0);
    assert_eq!(
        (s.ran(c, COMMAND_COMPLETE), s.seen(c, "i1")),
        (1, SUCCESSFUL),
        "a success"
    );
    // A failure in the step.
    let (mut s, c, target) = duel();
    s.listen(c, Vec::new());
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    s.w.destroy(target);
    s.frame(FRAME_MS);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1, "run before the step returned");
    assert_eq!(
        (s.seen(c, "i0"), s.seen(c, "i1")),
        (ATTACK, TARGET_DESTROYED),
        "a failure"
    );
    // At the world's end call: the event delivered inside the end, the creature's records reset when it returns.
    let (mut w, _, c) = owner();
    w.add_command(c, wait_of(1.0));
    begin(&mut w, c, wait_of(1.0));
    w.creature_data_mut(c).cast.ability = 9;
    w.take_raised_now();
    w.complete(&NoTables, c, FAILURE);
    assert!(
        w.take_raised_now()
            .iter()
            .any(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE),
        "delivered inside the end"
    );
    assert_eq!(w.creature_data(c).cast, CastRecord::RESET);
}

/// When a clear ends a command, the command's end shall queue its COMMAND_COMPLETE due now, to the owner, run at the
/// next drain and not inside the clear. [SendCommandComplete 0x00743DD0: AddEventDeltaTime(0, 0, id, id, 10, ev) at
/// 0x00743F2C]
#[test]
fn a_clears_command_complete_is_queued_for_the_next_drain() {
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    s.clear(c, false);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "not run inside the clear");
    s.drain();
    assert_eq!((s.ran(c, COMMAND_COMPLETE), s.seen(c, "i1")), (1, CLEARED));
    // Queued due now.
    let (mut w, _, c) = owner();
    begin(&mut w, c, of(WAIT));
    let _ = completes(&mut w, c);
    w.clock_mut().now = 4.0;
    w.clear_all_commands(&NoTables, c);
    let mut queued: Vec<_> = std::iter::from_fn(|| w.next_given_to())
        .filter(|(_, q)| q.event.kind == COMMAND_COMPLETE)
        .collect();
    assert_eq!(queued.len(), 1);
    let (to, q) = queued.remove(0);
    assert_eq!(
        (q.at, to, q.event.target, q.event.data.ints()[1]),
        (w.world_ms(), c, OBJECT_INVALID, CLEARED)
    );
}

/// Whenever the world is held, the delayed event queue shall keep a clear's COMMAND_COMPLETE until the hold ends, and a
/// step's end's shall be delivered all the same. [SendCommandComplete 0x00743DD0: AddEventDeltaTime at 0x00743F2C
/// against RunEventScript at 0x00743EFA]
#[test]
fn a_held_world_keeps_a_clears_command_complete_and_not_a_steps() {
    let (mut w, _, c) = owner();
    begin(&mut w, c, of(WAIT));
    let _ = completes(&mut w, c);
    w.set_held(true);
    w.clear_all_commands(&NoTables, c);
    assert!(completes(&mut w, c).is_empty(), "a clear's kept while held");
    w.set_held(false);
    assert_eq!(completes(&mut w, c), [(WAIT, CLEARED)], "given once let go");
    begin(&mut w, c, of(WAIT));
    w.set_held(true);
    w.complete(&NoTables, c, FAILURE);
    assert_eq!(completes(&mut w, c), [(WAIT, FAILURE)], "a step's end's while held");
}

/// When the success's COMMAND_COMPLETE script queues a command, the owner's step shall start it in that same step.
/// [StepCommands 0x0073D320: StartNextCommand at 0x0073D37C after the head's end; SendCommandComplete 0x00743EFA]
#[test]
fn a_command_queued_by_the_successs_command_complete_starts_in_that_step() {
    let (mut s, c) = alone();
    // AddCommand(OBJECT_SELF, CommandTurn(30.0), FALSE, FALSE, 0), once: for the Wait's end.
    #[rustfmt::skip]
    let queue_a_turn = vec![
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(F(30.0)),
        Op::Action { command: COMMAND_TURN, args: 1, },
        Op::SelfObject,
        Op::Action { command: ADD_COMMAND, args: 5, },
        // The command's answer.
        Op::MovSp(-4),
    ];
    s.listen(c, on(COMMAND_COMPLETE, queue_a_turn));
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!((s.current(c), s.ran(c, COMMAND_COMPLETE)), (WAIT, 0));
    s.frame(100.0);
    assert_eq!((s.ran(c, COMMAND_COMPLETE), s.previous(c)), (1, WAIT));
    assert_eq!(
        (s.current(c), s.waiting(c)),
        (TURN, vec![]),
        "queued by the handler, started in the same step"
    );
}

/// If the step's head ends a finished command whose signal is clear, then its end shall never run another end's
/// COMMAND_COMPLETE still waiting on the queue. [EndShared 0x00746900 at 0x007469EA; StepCommands 0x0073D377]
#[test]
fn a_silent_end_at_the_steps_head_runs_no_earlier_event() {
    struct Returns;
    impl crate::scripting::events::Scripts for Returns {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "s").then(|| Arc::new(Script::assemble("s", vec![Op::Retn])))
        }
    }
    let (mut w, _, c) = owner();
    w.script_state_mut(c).unwrap().script = "s".into();
    begin(&mut w, c, of(WAIT));
    w.clear_all_commands(&NoTables, c);
    begin(&mut w, c, quiet(WAIT));
    w.complete(&NoTables, c, SUCCESSFUL);
    crate::test_support::install_scripts(&mut w, Returns, None);
    end_finished_command(&mut w, &NoTables, c);
    assert!(w.take_delivered_now().ran.is_empty(), "no script run by the silent end");
    assert!(
        w.orders(c).unwrap().previous.as_ref().is_some_and(|q| q.silent),
        "the silent wait is the previous one"
    );
    assert_eq!(completes(&mut w, c), [(WAIT, CLEARED)], "the clear's event still waits");
}
