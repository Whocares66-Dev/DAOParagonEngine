//! The command chain's requirements: the queue (`CCObject` +0x2CC) and what puts a command in it, the add behaviours'
//! clears, the clears and removals the scripts and the engine run, the readers a script asks of the queue, the command
//! under way and the previous command, the result word, and hold position's answer to a party member's own move.

use super::*;
use crate::game::combat::ability::DISABLED;
use crate::game::combat::attack::FAILED;
use crate::game::commands::queue::{
    CommandsGda, filter_move_result, move_blocked_by_hold_position, queue_command_back,
};
use crate::game::commands::{COMMAND, EXECUTE_EFFECT, FLY, current_command_type};
use crate::game::party::membership::{ACTIVE, AVAILABLE, is_active_party_member, set_follower_state};
use crate::scripting::commands::names::{
    COMMAND_FLY, GET_COMMAND_INT, GET_LOCATION, GET_OBJECT_ACTIVE, REMOVE_COMMAND_BY_INDEX, SET_COMMAND_RESULT,
    SET_OBJECT_ACTIVE,
};
use crate::scripting::value::Engine;
use crate::test_support::TableRows;
use crate::world::state::engine_structures::EngineData;

/// Fixture: an id no object has.
const NOT_THERE: u32 = 0x0012_3456;
/// Fixture: a value left on the stack below a script command's arguments, which the command must not take.
const BELOW: i32 = 7;

/// The command a script holds, as the world keeps it.
fn data_of(v: &Value) -> CommandData {
    match v {
        Value::Engine(Engine {
            kind: COMMAND,
            data: id,
        }) => match id.as_deref() {
            Some(EngineData::Command(c)) => c.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// `GetCommandInt(command, 0)`: a wait's whole milliseconds.
fn int_0(s: &mut Stage, o: u32, command: Value) -> i32 {
    match s.cmd(o, GET_COMMAND_INT, &[command, I(0)])[..] {
        [I(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

/// The milliseconds of the waits in `o`'s queue, the next first, as a script reads them (`GetCommandQueueSize`,
/// `GetCommandByIndex`, `GetCommandInt`).
fn queue_ms(s: &mut Stage, o: u32) -> Vec<i32> {
    let [I(size)] = s.cmd(o, GET_COMMAND_QUEUE_SIZE, &[O(o)])[..] else {
        panic!("no size")
    };
    (0..size)
        .map(|i| {
            let c = s.cmd(o, GET_COMMAND_BY_INDEX, &[O(o), I(i)]).remove(0);
            int_0(s, o, c)
        })
        .collect()
}

/// The milliseconds of the wait under way on `o`; None with no command under way.
fn under_way_ms(s: &mut Stage, o: u32) -> Option<i32> {
    let c = s.cmd(o, GET_CURRENT_COMMAND, &[O(o)]).remove(0);
    (s.type_of(o, c.clone()) != 0).then(|| int_0(s, o, c))
}

/// The sequence numbers of the commands waiting in `o`'s queue, the next first, as a script holds them.
fn queue_ids(s: &mut Stage, o: u32) -> Vec<u64> {
    let [I(size)] = s.cmd(o, GET_COMMAND_QUEUE_SIZE, &[O(o)])[..] else {
        panic!("no size")
    };
    (0..size)
        .map(|i| {
            let c = s.cmd(o, GET_COMMAND_BY_INDEX, &[O(o), I(i)]).remove(0);
            data_of(&c).id
        })
        .collect()
}

/// A wait of `ms` milliseconds made by CommandWait.
fn wait_ms(s: &mut Stage, o: u32, ms: i32) -> Value {
    s.wait(o, ms as f32 / 1000.0)
}

/// A stage whose creature has a wait of each of `ms` queued (with nothing under way, or the first under way after one
/// step when `step`).
fn waits(ms: &[i32], step: bool) -> (Stage, u32) {
    let (mut s, c) = alone();
    for &m in ms {
        let wait = wait_ms(&mut s, c, m);
        s.give(c, &wait);
    }
    if step {
        s.frame(FRAME_MS);
    }
    (s, c)
}

/// `CommandFly(GetLocation(o))`: a command its constructor makes static (`Command` +0xC 1).
fn fly(s: &mut Stage, o: u32) -> Value {
    let here = s.cmd(o, GET_LOCATION, &[O(o)]).remove(0);
    s.cmd(o, COMMAND_FLY, &[here]).remove(0)
}

/// What a script command leaves on a stack that held [`BELOW`] under its arguments.
fn stack_after(s: &mut Stage, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops = vec![Op::Const(I(BELOW))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("queueing", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut s.functions()).unwrap();
    machine.stack().to_vec()
}

/// The ids `GetObjectById` (0x005D5BE0) does not find: the module, the stage's area, the party, OBJECT_INVALID and
/// an id no object has.
fn not_found(s: &Stage) -> [(&'static str, u32); 5] {
    [
        ("the module", s.w.module()),
        ("an area", s.area),
        ("the party", s.w.party()),
        ("OBJECT_INVALID", OBJECT_INVALID),
        ("an id not there", NOT_THERE),
    ]
}

/// When AddCommand queues a command, the command queue shall immediately put it at the front for bFront exactly 1 and
/// at the back for any other value. [ADDCOMMAND 0x0066E0E0: 0x0066E143; CCObject::QueueCommand 0x0073CD10: 0x0073CE93]
#[test]
fn a_command_lands_at_the_front_only_for_a_front_of_exactly_one() {
    // (case, bFront, whether the behaviour is given as a fifth argument, the queue after, in milliseconds)
    struct Case(&'static str, i32, bool, [i32; 3]);
    const CASES: [Case; 6] = [
        Case("1 is the front", 1, true, [3000, 1000, 2000]),
        Case("0 is the back", 0, true, [1000, 2000, 3000]),
        Case("2 is the back", 2, true, [1000, 2000, 3000]),
        Case("-1 is the back", -1, true, [1000, 2000, 3000]),
        Case("1 is the front with four arguments", 1, false, [3000, 1000, 2000]),
        Case("0 is the back with four arguments", 0, false, [1000, 2000, 3000]),
    ];
    for Case(case, front, five, after) in CASES {
        let (mut s, c) = waits(&[1000, 2000], false);
        let wait = wait_ms(&mut s, c, 3000);
        let mut args = vec![O(c), wait, I(front), I(0)];
        if five {
            args.push(I(0));
        }
        assert_eq!(s.cmd(c, ADD_COMMAND, &args), [I(1)], "{case}");
        assert_eq!(queue_ms(&mut s, c), after, "{case}");
    }
}

/// When AddCommand queues a command, the command queue shall immediately give it bStatic as its static word, nonzero
/// static and 0 not, whatever its constructor set. [ADDCOMMAND 0x0066E0E0: 0x0066E157, 0x0066E19B]
#[test]
fn add_command_writes_its_static_int_over_the_commands_static_word() {
    // (case, a Fly (static from its constructor) rather than a Wait, bStatic, kept by a clear)
    const CASES: [(&str, bool, i32, bool); 5] = [
        ("a Fly queued with 0 is not static", true, 0, false),
        ("a Fly queued with 1 is static", true, 1, true),
        ("a Wait queued with 0 is not static", false, 0, false),
        ("a Wait queued with 1 is static", false, 1, true),
        ("a Wait queued with 2 is static", false, 2, true),
    ];
    for (case, is_fly, is_static, kept) in CASES {
        let (mut s, c) = alone();
        let command = if is_fly { fly(&mut s, c) } else { s.wait(c, 1.0) };
        s.add(c, &command, 0, is_static, 0);
        s.clear(c, false);
        assert_eq!(s.waiting(c).len(), usize::from(kept), "{case}");
    }
}

/// When AddCommand is called, the script command shall immediately push 1 once the command is queued, and 0,
/// queueing nothing, for an object GetObjectById does not find or a null command. [ADDCOMMAND 0x0066E0E0: 0x0066E186,
/// 0x0066E195, 0x0066E1B4]
#[test]
fn add_command_answers_whether_it_queued() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 1.0);
    for (case, id) in not_found(&s) {
        assert_eq!(
            s.cmd(c, ADD_COMMAND, &[O(id), wait.clone(), I(0), I(0), I(0)]),
            [I(0)],
            "{case}"
        );
        assert_eq!(
            s.w.orders(id).map_or(0, |o| o.commands.len()),
            0,
            "{case}: nothing queued"
        );
    }
    let none = s.cmd(c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(
        s.cmd(c, ADD_COMMAND, &[O(c), none, I(0), I(0), I(0)]),
        [I(0)],
        "a null command"
    );
    assert!(s.waiting(c).is_empty(), "a null command: nothing queued");
    assert_eq!(
        s.cmd(c, ADD_COMMAND, &[O(c), wait, I(1), I(0), I(0)]),
        [I(1)],
        "a creature and a command"
    );
    assert_eq!(s.waiting(c), [WAIT]);
}

/// When a command is queued with the add behaviour -1, the command queue shall immediately clear as commands.gda's row
/// for its type says: AddBehaviorSelf if the command under way has the type, else AddBehavior.
/// [CCObject::QueueCommand 0x0073CD10: 0x0073CDF4; CCObject::GetCurrentCommandType 0x0073C600]
#[test]
fn the_add_behaviour_minus_one_reads_the_types_row_of_commands_gda() {
    /// commands.gda as these cases give it: a Wait and a Turn each append (AddBehavior 0) and hard-clear behind a
    /// command of their own type under way (AddBehaviorSelf 2).
    const ROWS: Tables = Tables {
        ints: &[
            (crate::tables::commands::ID, "AddBehavior", WAIT, 0),
            (crate::tables::commands::ID, "AddBehaviorSelf", WAIT, 2),
            (crate::tables::commands::ID, "AddBehavior", TURN, 0),
            (crate::tables::commands::ID, "AddBehaviorSelf", TURN, 2),
        ],
        ..Tables::NONE
    };
    /// An add behaviour below 0 other than -1, which AddCommand hands on as it is.
    const NEGATIVE: i32 = -2;
    // (case, the first of two waits under way, the table given, a Turn added (else a Wait), the behaviour given (None:
    // AddCommand's four arguments), the command under way after, the queue after)
    struct Case(&'static str, bool, bool, bool, Option<i32>, i32, &'static [i32]);
    const CASES: [Case; 6] = [
        Case(
            "the type under way reads AddBehaviorSelf",
            true,
            true,
            false,
            Some(FROM_TABLE),
            0,
            &[WAIT],
        ),
        Case(
            "another type reads AddBehavior",
            true,
            true,
            true,
            Some(FROM_TABLE),
            WAIT,
            &[WAIT, TURN],
        ),
        Case(
            "a type only queued does not count",
            false,
            true,
            false,
            Some(FROM_TABLE),
            0,
            &[WAIT, WAIT, WAIT],
        ),
        Case(
            "four arguments read the row as -1 does",
            true,
            true,
            false,
            None,
            0,
            &[WAIT],
        ),
        Case(
            "no commands.gda clears nothing",
            true,
            false,
            false,
            Some(FROM_TABLE),
            WAIT,
            &[WAIT, WAIT],
        ),
        Case(
            "an override of -2 is itself and clears nothing",
            true,
            true,
            false,
            Some(NEGATIVE),
            WAIT,
            &[WAIT, WAIT],
        ),
    ];
    for Case(case, step, table, turn, behaviour, current, queue) in CASES {
        let (mut s, c) = waits(&[5000, 5000], step);
        if table {
            s.data = Some(&ROWS);
        }
        let added = if turn {
            s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0)
        } else {
            s.wait(c, 5.0)
        };
        let mut args = vec![O(c), added, I(0), I(0)];
        args.extend(behaviour.map(I));
        assert_eq!(s.cmd(c, ADD_COMMAND, &args), [I(1)], "{case}");
        assert_eq!((s.current(c), s.waiting(c)), (current, queue.to_vec()), "{case}");
        let ended: &[(i32, i32)] = if step && current == 0 { &[(WAIT, CLEARED)] } else { &[] };
        assert_eq!(s.completes(c), ended, "{case}");
    }
}

/// When a command is queued with an add behaviour of 1, 2 or another value, the command queue shall immediately clear
/// softly, hard, or nothing before it queues the command. [CCObject::QueueCommand 0x0073CD10: 0x0073CE64..0x0073CE90]
#[test]
fn each_add_behaviour_clears_as_its_number_says() {
    // (case, the add behaviour, the command under way after (a draw of weapons, which a soft clear leaves), the queue's
    // milliseconds after: a plain wait of 1000, a static one of 2000 and the new one of 3000)
    const CASES: [(&str, i32, i32, &[i32]); 7] = [
        ("0 clears nothing", 0, SHEATHING, &[1000, 2000, 3000]),
        ("1 clears softly", 1, SHEATHING, &[2000, 3000]),
        ("2 clears hard", 2, 0, &[2000, 3000]),
        ("4 clears nothing", 4, SHEATHING, &[1000, 2000, 3000]),
        ("7 clears nothing", 7, SHEATHING, &[1000, 2000, 3000]),
        ("-2 clears nothing", -2, SHEATHING, &[1000, 2000, 3000]),
        ("-5 clears nothing", -5, SHEATHING, &[1000, 2000, 3000]),
    ];
    for (case, behaviour, current, queue) in CASES {
        let (mut s, c) = alone();
        s.drawing(c);
        let (plain, kept, new) = (
            wait_ms(&mut s, c, 1000),
            wait_ms(&mut s, c, 2000),
            wait_ms(&mut s, c, 3000),
        );
        s.add(c, &plain, 0, 0, 0);
        s.add(c, &kept, 0, 1, 0);
        s.add(c, &new, 0, 0, behaviour);
        assert_eq!(s.current(c), current, "{case}");
        assert_eq!(queue_ms(&mut s, c), queue, "{case}");
        let ended: &[(i32, i32)] = if current == 0 { &[(SHEATHING, CLEARED)] } else { &[] };
        assert_eq!(s.completes(c), ended, "{case}");
    }
}

/// When a creature is given a command with the add behaviour 3, the command queue shall immediately clear hard if the
/// command's object 0 is not its attack target, and softly if it is. [CCObject::QueueCommand 0x0073CD10:
/// 0x0073CE2A..0x0073CE56]
#[test]
fn add_behaviour_3_clears_hard_only_off_the_attack_target() {
    // (case, the command's object 0 is the attack target, the draw under way (uninterruptible) ended)
    const CASES: [(&str, bool, bool); 2] = [
        ("at the attack target: soft, the draw goes on", true, false),
        ("at another object: hard, the draw ends", false, true),
    ];
    for (case, same, ends) in CASES {
        let (mut s, c) = alone();
        let target = s.creature(Vec3::new(20.0, 0.0, 0.0));
        let other = s.creature(Vec3::new(0.0, 20.0, 0.0));
        // The creature's attack target (its combat record's +4), as an attack's start leaves it (0x00742FD0).
        s.w.creature_data_mut(c).combat.set_attack_target(Some(target));
        s.drawing(c);
        let at = if same { target } else { other };
        let attack = s.cmd(c, COMMAND_ATTACK, &[O(at), I(0)]).remove(0);
        s.add(c, &attack, 0, 0, 3);
        assert_eq!(s.current(c) == 0, ends, "{case}");
        assert_eq!(s.waiting(c), [ATTACK], "{case}");
    }
}

/// When a player's command is queued, the owner's script shall immediately run PLAYER_COMMAND_ADDED (94), creator and
/// object 0 the owner, int 0 the type, before the add behaviour's clear and before the command is in the queue.
/// [CCObject::QueueCommand 0x0073CD10: 0x0073CD94, 0x0073CDD1; CCObject::QueuePlayerCommand 0x0073D060]
#[test]
fn a_players_command_runs_player_command_added_before_its_clear() {
    /// The ways a command reaches the queue.
    #[derive(Clone, Copy, Debug)]
    enum By {
        /// The player's order of an attack, the stage's table hard-clearing behind it.
        PlayersAttack,
        /// The player's order of an ability with the install's commands.gda (row 25, AddBehavior 2).
        PlayersAbility,
        /// A script's AddCommand of a command the player issued (GetCurrentCommand of the order under way).
        ScriptOfPlayers,
        /// The engine's own add of a command the player issued.
        EngineOfPlayers,
        /// A script's own command: no event.
        Script,
    }
    // (case, how, the events run, the type the event names)
    const CASES: [(&str, By, i32, i32); 5] = [
        ("the player's attack", By::PlayersAttack, 1, ATTACK),
        (
            "the player's ability with the game's table",
            By::PlayersAbility,
            1,
            USE_ABILITY,
        ),
        ("a script re-adding a player's command", By::ScriptOfPlayers, 1, WAIT),
        (
            "the engine adding a player's command",
            By::EngineOfPlayers,
            1,
            MOVE_TO_LOCATION,
        ),
        ("a script's own command", By::Script, 0, 0),
    ];
    for (case, by, runs, kind) in CASES {
        let (mut s, c) = alone();
        let data: &'static (dyn Data + Sync) = match by {
            By::PlayersAbility => &CommandsGda,
            _ => &BEHAVIOURS,
        };
        s.data = Some(data);
        let (first, second) = (s.wait(c, 5.0), s.wait(c, 5.0));
        s.give(c, &first);
        s.give(c, &second);
        s.frame(FRAME_MS);
        s.listen(c, Vec::new());
        if let By::ScriptOfPlayers = by {
            // A Wait the player ordered, as a script holds it (GetCurrentCommand of the order under way).
            let order = CommandData {
                kind: WAIT,
                player_issued: true,
                ..CommandData::default()
            };
            let id = EngineData::Command(order);
            s.add(c, &Value::Engine(Engine::new(COMMAND, id)), 0, 0, 0);
        } else {
            let order = |kind, objects: Vec<u32>| CommandData {
                kind,
                ints: vec![0],
                objects,
                ..CommandData::default()
            };
            match by {
                By::PlayersAttack => {
                    let target = s.creature(Vec3::new(20.0, 0.0, 0.0));
                    assert!(queue_player_command(
                        &mut s.functions().game,
                        c,
                        order(ATTACK, vec![target]),
                        false
                    ));
                }
                By::PlayersAbility => {
                    assert!(queue_player_command(
                        &mut s.functions().game,
                        c,
                        order(USE_ABILITY, vec![]),
                        false
                    ));
                }
                By::EngineOfPlayers => {
                    drop(s.functions());
                    let mut engine = order(MOVE_TO_LOCATION, vec![]);
                    engine.player_issued = true;
                    assert!(s.w.add_command(c, engine), "{case}");
                }
                By::Script => {
                    let third = s.wait(c, 5.0);
                    s.give(c, &third);
                }
                By::ScriptOfPlayers => unreachable!(),
            }
        }
        assert_eq!(
            s.ran(c, PLAYER_COMMAND_ADDED),
            runs,
            "{case}: run before the call returned"
        );
        if runs == 0 {
            continue;
        }
        assert_eq!(
            (s.seen(c, "kind"), s.seen(c, "i0")),
            (PLAYER_COMMAND_ADDED, kind),
            "{case}"
        );
        let o = s.w.script_state(c).unwrap();
        assert_eq!(o.locals.objects.get("o0").copied(), Some(c), "{case}");
        assert_eq!(o.locals.objects.get("creator").copied(), Some(c), "{case}");
        // As the event ran: a Wait under way and one queued, so neither the clear nor the queueing had come.
        assert_eq!((s.seen(c, "cur"), s.seen(c, "queued")), (WAIT, 1), "{case}");
        if matches!(by, By::PlayersAttack | By::PlayersAbility) {
            // After: the table's hard clear done, the order alone in the queue.
            assert_eq!((s.current(c), s.waiting(c)), (0, vec![kind]), "{case}");
            assert_eq!(s.completes(c), [(WAIT, CLEARED)], "{case}");
        }
    }
    let (mut s, _) = alone();
    let order = CommandData {
        kind: WAIT,
        ..CommandData::default()
    };
    assert!(
        !queue_player_command(&mut s.functions().game, NOT_THERE, order, false),
        "no such object"
    );
}

/// When the player orders a creature to attack an object, the command queue shall immediately run the creature's
/// PLAYER_COMMAND_ADDED, clear as commands.gda's row 1 says (softly in the game's table), and put the attack, object 0
/// the target, at the front of the queue; then the creature's script shall immediately run ORDER_RECEIVED (90), creator
/// the creature and target the object, with the attack in the queue. An order to an object that is no creature shall
/// queue nothing and run nothing. [Orders::Attack 0x007F6410: GetCreatureById at 0x007F6445, then QueuePlayerCommand(1,
/// data, front 1); CCObject::QueuePlayerCommand 0x0073D060; Orders::OrderReceived 0x007F6370: type 0x5A, the creator the
/// creature's id, the target the object]
#[test]
fn the_players_attack_order_goes_in_front_after_its_soft_clear_then_tells_the_creature() {
    use crate::gui::explore_actions::{ORDER_RECEIVED, attack_order};
    use crate::scripting::commands::names::{GET_EVENT_TARGET, SET_LOCAL_OBJECT};
    // The event's target, kept by the creature's script as it runs ORDER_RECEIVED (the recorder keeps its creator).
    let tail = on(
        ORDER_RECEIVED,
        vec![
            event(),
            Op::Action {
                command: GET_EVENT_TARGET,
                args: 1,
            },
            Op::Const(Value::String("order target".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
        ],
    );
    // (case, the ordered is a creature)
    const CASES: [(&str, bool); 2] = [("a creature", true), ("the area, no creature", false)];
    for (case, creature) in CASES {
        let (mut s, c) = alone();
        s.data = Some(&CommandsGda);
        let target = s.creature(Vec3::new(20.0, 0.0, 0.0));
        let ordered = if creature { c } else { s.area };
        // A draw under way (it gives way to no soft clear), a plain wait, a static one and another plain one queued.
        s.drawing(c);
        let (plain, kept, other) = (
            wait_ms(&mut s, c, 1000),
            wait_ms(&mut s, c, 2000),
            wait_ms(&mut s, c, 3000),
        );
        s.add(c, &plain, 0, 0, 0);
        s.add(c, &kept, 0, 1, 0);
        s.add(c, &other, 0, 0, 0);
        s.listen(ordered, tail.clone());
        attack_order(&mut s.functions(), ordered, target);
        if !creature {
            assert_eq!(
                (s.ran(ordered, PLAYER_COMMAND_ADDED), s.ran(ordered, ORDER_RECEIVED)),
                (0, 0),
                "{case}"
            );
            assert_eq!(
                queue_ms(&mut s, c),
                [1000, 2000, 3000],
                "{case}: the creature's queue as it was"
            );
            continue;
        }
        assert_eq!(
            (s.ran(c, PLAYER_COMMAND_ADDED), s.ran(c, ORDER_RECEIVED)),
            (1, 1),
            "{case}"
        );
        // ORDER_RECEIVED ran last, the soft clear done and the attack queued: the draw goes on, the static wait behind
        // the attack.
        assert_eq!(s.seen(c, "kind"), ORDER_RECEIVED, "{case}");
        assert_eq!((s.seen(c, "cur"), s.seen(c, "queued")), (SHEATHING, 2), "{case}");
        let o = s.w.script_state(c).unwrap();
        assert_eq!(o.locals.objects.get("creator").copied(), Some(c), "{case}");
        assert_eq!(o.locals.objects.get("order target").copied(), Some(target), "{case}");
        assert_eq!((s.current(c), s.waiting(c)), (SHEATHING, vec![ATTACK, WAIT]), "{case}");
        assert_eq!(queue_ms(&mut s, c)[1], 2000, "{case}: the static wait kept");
        assert_eq!(s.completes(c), [], "{case}: the queued waits freed with no event");
    }
}

/// When a clear runs, the command queue shall immediately drop each queued command whose static word is 0, with no
/// event and not as the previous command, and keep the static ones in their order.
/// [CCObject::ForScript_ClearAllCommands 0x0073C930: 0x0073C985..0x0073C9A3]
#[test]
fn a_clear_drops_the_queued_commands_not_static_with_no_event() {
    /// The clears a queue meets.
    #[derive(Clone, Copy, Debug)]
    enum Clear {
        /// ClearAllCommands(o, FALSE).
        Soft,
        /// ClearAllCommands(o, TRUE).
        Hard,
        /// SetObjectActive(o, FALSE): `CCObject::SetActive` 0x00698CD0's `ClearAllCommands(1, 1)`.
        Deactivation,
        /// A creature made a statue: `CCCreature::SetIsStatue`'s `ClearAllCommands(1, 1)` (0x0069F4B3).
        Statue,
    }
    const CLEARS: [Clear; 4] = [Clear::Soft, Clear::Hard, Clear::Deactivation, Clear::Statue];
    for clear in CLEARS {
        let (mut s, c) = alone();
        for (ms, is_static) in [(1000, 1), (2000, 0), (3000, 1), (4000, 0)] {
            let wait = wait_ms(&mut s, c, ms);
            s.add(c, &wait, 0, is_static, 0);
        }
        match clear {
            Clear::Soft => s.clear(c, false),
            Clear::Hard => s.clear(c, true),
            Clear::Deactivation => {
                s.cmd(c, SET_OBJECT_ACTIVE, &[O(c), I(0), I(0), I(0)]);
            }
            Clear::Statue => crate::world::creature::setters::set_is_statue(&mut s.w, &crate::game::NoTables, c, true),
        }
        assert_eq!(queue_ms(&mut s, c), [1000, 3000], "{clear:?}");
        assert!(s.queued().is_empty(), "{clear:?}: no event");
        assert_eq!(s.previous(c), 0, "{clear:?}: none is the previous command");
    }
}

/// When a clear finds a command under way that is not static, the command queue shall immediately end it with -2, its
/// COMMAND_COMPLETE queued, if the clear is hard, its front sub-action is interruptible or it has none left.
/// [CCObject::ClearCurrentCommand 0x0073C730: 0x0073C76D..0x0073C77F; Commands::SendCommandComplete 0x00743DD0:
/// 0x00743F2C]
#[test]
fn a_clear_ends_the_command_under_way_as_its_front_sub_action_allows() {
    /// The commands under way a clear meets.
    #[derive(Clone, Copy, Debug)]
    enum UnderWay {
        /// A wait: its sub-action added with the byte 0 (0x00742950).
        Wait,
        /// A draw of weapons: added with the byte 1 (0x00742A99).
        Draw,
        /// A script's PlayAnimation: its sub-action's byte set unless the command's flag 7 is (0x0074497B).
        ScriptsAnimation,
        /// The idle twitch's PlayAnimation: flag 7 set (`UpdateIdleTwitch` 0x006AB6E0), queued with the signal clear
        /// (0x006AB8C5), so it ends with no event.
        IdleTwitch,
        /// An ExecuteEffect: sub-action 51 added with the byte 0 (0x00742BEB).
        ExecuteEffect,
        /// A wait of 0 ms, whose sub-action answered 1 in the step: no sub-action left.
        Finished,
        /// An attack walking to a target out of reach: its approach added with the byte 0 (0x007431E3).
        Approaching,
        /// A turn still turning: its sub-action added with the byte 0 (0x00742254).
        Turning,
    }
    /// A row the animation table names, and the seconds of the creature's clip for it.
    const ROW: i32 = 640;
    const CLIP_SECONDS: f32 = 5.0;
    // (case, the command under way, its type, its front sub-action interruptible, its end sends COMMAND_COMPLETE)
    const UNDER_WAY: [(&str, UnderWay, i32, bool, bool); 8] = [
        ("a wait", UnderWay::Wait, WAIT, true, true),
        ("a draw of weapons", UnderWay::Draw, SHEATHING, false, true),
        (
            "a script's animation",
            UnderWay::ScriptsAnimation,
            PLAY_ANIMATION,
            false,
            true,
        ),
        ("an idle twitch", UnderWay::IdleTwitch, PLAY_ANIMATION, true, false),
        ("an ExecuteEffect", UnderWay::ExecuteEffect, EXECUTE_EFFECT, true, true),
        ("a finished command", UnderWay::Finished, WAIT, true, true),
        ("an attack still approaching", UnderWay::Approaching, ATTACK, true, true),
        ("a turn still turning", UnderWay::Turning, TURN, true, true),
    ];
    // (case, the script command, its int (None: ClearCurrentCommand), hard)
    const CLEARS: [(&str, u16, Option<i32>, bool); 5] = [
        ("ClearAllCommands(FALSE)", CLEAR_ALL_COMMANDS, Some(0), false),
        ("ClearAllCommands(TRUE)", CLEAR_ALL_COMMANDS, Some(1), true),
        ("ClearAllCommands(2), soft", CLEAR_ALL_COMMANDS, Some(2), false),
        ("ClearAllCommands(-1), soft", CLEAR_ALL_COMMANDS, Some(-1), false),
        ("ClearCurrentCommand, hard", CLEAR_CURRENT_COMMAND, None, true),
    ];
    for (under_way, how, kind, interruptible, signal) in UNDER_WAY {
        for (clear, command, int, hard) in CLEARS {
            let case = format!("{under_way}, {clear}");
            let (mut s, mut c) = alone();
            match how {
                UnderWay::Wait => {
                    let wait = s.wait(c, 5.0);
                    s.give(c, &wait);
                    s.frame(FRAME_MS);
                }
                UnderWay::Draw => s.drawing(c),
                UnderWay::ScriptsAnimation => {
                    let table: &'static TableRows = Box::leak(Box::new(TableRows::default().text(
                        crate::tables::anim_base::ID,
                        "AnimName",
                        ROW,
                        "wave",
                    )));
                    s.data = Some(table);
                    s.bodies.get_mut(&c).unwrap().clips.insert(ROW, CLIP_SECONDS);
                    let play = s.cmd(c, COMMAND_PLAY_ANIMATION, &[I(ROW), I(1), I(0), I(1)]).remove(0);
                    s.give(c, &play);
                    s.frame(FRAME_MS);
                }
                UnderWay::IdleTwitch => {
                    let twitch = crate::animation::idle_twitch::queued_commands(false, TWITCH_ROW).remove(0);
                    s.w.add_command(c, twitch);
                    s.w.start_next(c, &crate::game::NoTables);
                }
                UnderWay::ExecuteEffect => {
                    let effect = CommandData {
                        kind: EXECUTE_EFFECT,
                        ..CommandData::default()
                    };
                    s.w.add_command(c, effect);
                    s.w.start_next(c, &crate::game::NoTables);
                }
                UnderWay::Finished => {
                    let wait = s.wait(c, 0.0);
                    s.give(c, &wait);
                    s.frame(FRAME_MS);
                }
                UnderWay::Approaching => {
                    let target;
                    (s, c, target) = duel();
                    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
                    s.give(c, &attack);
                    s.frames(2);
                }
                UnderWay::Turning => {
                    let turn = s.cmd(c, COMMAND_TURN, &[F(135.0)]).remove(0);
                    s.give(c, &turn);
                    s.frame(FRAME_MS);
                    assert!(!s.w.finished(c), "{case}: still turning");
                }
            }
            assert_eq!(s.current(c), kind, "{case}: under way");
            s.queued();
            s.listen(c, Vec::new());
            let mut args = vec![O(c)];
            args.extend(int.map(I));
            s.cmd(c, command, &args);
            let ends = hard || interruptible;
            assert_eq!(s.current(c) == 0, ends, "{case}");
            if !ends {
                assert!(s.queued().is_empty(), "{case}: no event");
                continue;
            }
            assert_eq!(s.previous(c), kind, "{case}: the previous command");
            assert_eq!(
                s.ran(c, COMMAND_COMPLETE),
                0,
                "{case}: queued, not run inside the clear"
            );
            s.drain();
            assert_eq!(s.ran(c, COMMAND_COMPLETE), i32::from(signal), "{case}");
            if signal {
                assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (kind, CLEARED), "{case}");
            }
        }
    }
}

/// The idle twitch's first row (`TWITCH_FIRST` + 1, a twitch of `UpdateIdleTwitch` 0x006AB6E0).
const TWITCH_ROW: i32 = crate::animation::idle_twitch::TWITCH_FIRST + 1;

/// When a script calls ClearCurrentCommand, the command queue shall immediately end the command under way as a hard
/// clear does and leave the queued commands as they are, begun or not. [CLEARCURRENTCOMMAND 0x0065BF50: 0x0065BF8A;
/// CCObject::ClearCurrentCommand 0x0073C730: 0x0073C73D]
#[test]
fn clear_current_command_ends_the_command_under_way_alone() {
    // (case, a wait under way, the command under way after, the queue after (a static wait of 2000, a plain one of
    // 3000), the COMMAND_COMPLETE queued)
    const CASES: [(&str, bool, Option<i32>, [i32; 2], &[(i32, i32)]); 2] = [
        (
            "a wait under way ends, the queue stays",
            true,
            None,
            [2000, 3000],
            &[(WAIT, CLEARED)],
        ),
        (
            "nothing under way: nothing ends or begins",
            false,
            None,
            [2000, 3000],
            &[],
        ),
    ];
    for (case, step, after, queue, ended) in CASES {
        let (mut s, c) = alone();
        if step {
            let wait = wait_ms(&mut s, c, 1000);
            s.give(c, &wait);
            s.frame(FRAME_MS);
        }
        let (kept, plain) = (wait_ms(&mut s, c, 2000), wait_ms(&mut s, c, 3000));
        s.add(c, &kept, 0, 1, 0);
        s.add(c, &plain, 0, 0, 0);
        s.queued();
        s.cmd(c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        assert_eq!(under_way_ms(&mut s, c), after, "{case}");
        assert_eq!(queue_ms(&mut s, c), queue, "{case}");
        assert_eq!(s.completes(c), ended, "{case}");
    }
}

/// Whenever the command under way is static, the command queue shall never end it by ClearAllCommands,
/// ClearCurrentCommand, RemoveCommand or an add behaviour's hard clear; its own finish ends it with 1.
/// [CCObject::ClearCurrentCommand 0x0073C730: 0x0073C749..0x0073C759; ForScript_RemoveCommand 0x0073C9E0: 0x0073CA0D;
/// ForScript_ClearAllCommands 0x0073C930: 0x0073C9BE]
#[test]
fn a_static_command_under_way_survives_every_script_clear() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.add(c, &wait, 0, 1, 0);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), WAIT);
    s.clear(c, false);
    assert_eq!(s.current(c), WAIT, "ClearAllCommands, soft");
    s.clear(c, true);
    assert_eq!(s.current(c), WAIT, "ClearAllCommands, hard");
    s.cmd(c, CLEAR_CURRENT_COMMAND, &[O(c)]);
    assert_eq!(s.current(c), WAIT, "ClearCurrentCommand");
    let under_way = s.cmd(c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    s.cmd(c, REMOVE_COMMAND, &[O(c), under_way]);
    assert_eq!(s.current(c), WAIT, "RemoveCommand");
    let behind = s.wait(c, 1.0);
    s.add(c, &behind, 0, 0, 2);
    assert_eq!(
        (s.current(c), s.waiting(c)),
        (WAIT, vec![WAIT]),
        "an add behaviour's hard clear"
    );
    assert!(s.queued().is_empty(), "no event");
    s.frames(4);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// If a clear asks for static commands (a deactivation, a statue), then the command queue shall immediately end a
/// static command under way with -2 and queue its COMMAND_COMPLETE. [CCObject::SetActive 0x00698CD0;
/// CCCreature::SetIsStatue 0x0069F4B3; CCObject::ClearCurrentCommand 0x0073C730: 0x0073C752]
#[test]
fn a_clear_that_asks_for_static_commands_ends_a_static_one_under_way() {
    // (case, by SetObjectActive(FALSE), else by a statue)
    const CASES: [(&str, bool); 2] = [("a deactivation", true), ("a statue", false)];
    for (case, deactivation) in CASES {
        let (mut s, c) = alone();
        let wait = s.wait(c, 5.0);
        s.add(c, &wait, 0, 1, 0);
        s.frame(FRAME_MS);
        if deactivation {
            s.cmd(c, SET_OBJECT_ACTIVE, &[O(c), I(0), I(0), I(0)]);
            assert_eq!(s.cmd(c, GET_OBJECT_ACTIVE, &[O(c)]), [I(0)], "{case}");
        } else {
            crate::world::creature::setters::set_is_statue(&mut s.w, &crate::game::NoTables, c, true);
        }
        assert_eq!((s.current(c), s.previous(c)), (0, WAIT), "{case}");
        assert_eq!(s.completes(c), [(WAIT, CLEARED)], "{case}");
    }
}

/// When a script calls ClearAllCommands, the script command shall immediately answer 1 for an object GetObjectById
/// finds, whatever it cleared, and 0 for any other id. [CLEARALLCOMMANDS 0x0065BDE0: 0x0065BE3C, 0x0065BE50]
#[test]
fn clear_all_commands_answers_1_for_any_object_it_finds() {
    // (case, a wait under way, the int)
    const FOUND: [(&str, bool, i32); 4] = [
        ("nothing to clear, hard", false, 1),
        ("nothing to clear, soft", false, 0),
        ("a wait cleared", true, 1),
        ("a wait cleared softly", true, 0),
    ];
    for (case, step, hard) in FOUND {
        let given: &[i32] = if step { &[5000] } else { &[] };
        let (mut s, c) = waits(given, step);
        assert_eq!(s.cmd(c, CLEAR_ALL_COMMANDS, &[O(c), I(hard)]), [I(1)], "{case}");
    }
    let (mut s, c) = alone();
    for (case, id) in not_found(&s) {
        assert_eq!(s.cmd(c, CLEAR_ALL_COMMANDS, &[O(id), I(1)]), [I(0)], "{case}");
    }
}

/// When a queue's script command names the module, an area, the party or an id not there, the command queue shall
/// immediately change nothing and answer as it does for no object. [GetObjectById 0x005D5BE0; CLEARALLCOMMANDS
/// 0x0065BDE0: 0x0065BE3C; CLEARCURRENTCOMMAND 0x0065BF50: 0x0065BF7E; REMOVECOMMAND 0x0066EB20: 0x0066EB6E;
/// REMOVECOMMANDBYINDEX 0x0065C040: 0x0065C09A; GETCOMMANDBYINDEX 0x0065BFA0: 0x0065C000; GETCOMMANDQUEUESIZE
/// 0x0066D1C0: 0x0066D1F4; GETCURRENTCOMMAND 0x0065BEF0: 0x0065BEFD; GETPREVIOUSCOMMAND 0x0065BE80: 0x0065BEB0;
/// SETCOMMANDRESULT 0x0065C0B0: 0x0065C0F6]
#[test]
fn the_queues_script_commands_change_nothing_for_an_id_get_object_by_id_does_not_find() {
    /// What a script command answers for no object.
    #[derive(Clone, Copy, Debug)]
    enum Answer {
        Nothing,
        Zero,
        NullCommand,
    }
    let (mut s, c) = alone();
    let wait = s.wait(c, 1.0);
    let held = data_of(&wait);
    // A record of each id that has one, holding a wait queued, under way and ended.
    for (_, id) in not_found(&s) {
        if let Some(o) = s.w.orders_mut(id) {
            o.commands.push_back(held.clone());
            o.current = Some(held.clone());
            o.previous = Some(held.clone());
        }
    }
    let null = Value::Engine(Engine::null(COMMAND));
    // (case, the command, its arguments after the object, its answer)
    let commands: [(&str, u16, Vec<Value>, Answer); 10] = [
        ("ClearAllCommands", CLEAR_ALL_COMMANDS, vec![I(1)], Answer::Zero),
        ("ClearCurrentCommand", CLEAR_CURRENT_COMMAND, vec![], Answer::Nothing),
        ("RemoveCommand", REMOVE_COMMAND, vec![wait.clone()], Answer::Nothing),
        (
            "RemoveCommand of a null command",
            REMOVE_COMMAND,
            vec![null],
            Answer::Nothing,
        ),
        (
            "RemoveCommandByIndex",
            REMOVE_COMMAND_BY_INDEX,
            vec![I(0)],
            Answer::Nothing,
        ),
        (
            "GetCommandByIndex",
            GET_COMMAND_BY_INDEX,
            vec![I(0)],
            Answer::NullCommand,
        ),
        ("GetCommandQueueSize", GET_COMMAND_QUEUE_SIZE, vec![], Answer::Zero),
        ("GetCurrentCommand", GET_CURRENT_COMMAND, vec![], Answer::NullCommand),
        ("GetPreviousCommand", GET_PREVIOUS_COMMAND, vec![], Answer::NullCommand),
        ("SetCommandResult", SET_COMMAND_RESULT, vec![I(9)], Answer::Nothing),
    ];
    for (command_case, command, rest, answer) in commands {
        for (id_case, id) in not_found(&s) {
            let case = format!("{command_case}, {id_case}");
            let mut args = vec![O(id)];
            args.extend(rest.iter().cloned());
            let got = s.cmd(c, command, &args);
            match answer {
                Answer::Nothing => assert_eq!(got, [], "{case}"),
                Answer::Zero => assert_eq!(got, [I(0)], "{case}"),
                Answer::NullCommand => {
                    let [ref v] = got[..] else { panic!("{case}: {got:?}") };
                    assert_eq!(s.type_of(c, v.clone()), 0, "{case}");
                }
            }
            if let Some(o) = s.w.orders(id) {
                assert_eq!(
                    o.commands.iter().map(|q| q.id).collect::<Vec<_>>(),
                    [held.id],
                    "{case}: queue"
                );
                assert_eq!(o.current.as_ref().map(|q| q.id), Some(held.id), "{case}: under way");
                assert_eq!(o.previous.as_ref().map(|q| q.id), Some(held.id), "{case}: previous");
                assert_eq!(o.command_result, 0, "{case}: result word");
            }
        }
    }
    assert!(s.queued().is_empty(), "no event");
    assert_eq!(
        s.w.orders(c).unwrap().command_result,
        0,
        "the caller's own result word is not written"
    );
}

/// When a queue's script command runs, the script command shall immediately pop its arguments and push only its
/// answer: one int, one command, or nothing. [ADDCOMMAND 0x0066E0E0: 0x0066E1B4; CLEARALLCOMMANDS 0x0065BDE0;
/// CLEARCURRENTCOMMAND 0x0065BF50: 0x0065BF8F; REMOVECOMMAND 0x0066EB20: 0x0066EB8B; REMOVECOMMANDBYINDEX 0x0065C040:
/// 0x0065C0A7; GETCOMMANDBYINDEX 0x0065BFA0: 0x0065C019; GETCOMMANDQUEUESIZE 0x0066D1C0: 0x0066D20A; GETCURRENTCOMMAND
/// 0x0065BEF0; GETPREVIOUSCOMMAND 0x0065BE80; SETCOMMANDRESULT 0x0065C0B0: 0x0065C102]
#[test]
fn the_queues_script_commands_pop_their_arguments_and_push_their_answer() {
    /// What a script command pushes.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Pushed {
        Nothing,
        Int,
        Command,
    }
    let (mut s, c) = waits(&[1000, 2000, 3000], true);
    let held = s.cmd(c, GET_COMMAND_BY_INDEX, &[O(c), I(1)]).remove(0);
    let new = s.wait(c, 4.0);
    // (case, the command, its arguments, what it pushes)
    let cases: [(&str, u16, Vec<Value>, Pushed); 11] = [
        (
            "AddCommand",
            ADD_COMMAND,
            vec![O(c), new, I(0), I(0), I(0)],
            Pushed::Int,
        ),
        ("GetCommandQueueSize", GET_COMMAND_QUEUE_SIZE, vec![O(c)], Pushed::Int),
        (
            "GetCommandByIndex",
            GET_COMMAND_BY_INDEX,
            vec![O(c), I(0)],
            Pushed::Command,
        ),
        ("GetCurrentCommand", GET_CURRENT_COMMAND, vec![O(c)], Pushed::Command),
        ("GetPreviousCommand", GET_PREVIOUS_COMMAND, vec![O(c)], Pushed::Command),
        (
            "SetCommandResult",
            SET_COMMAND_RESULT,
            vec![O(c), I(4)],
            Pushed::Nothing,
        ),
        ("RemoveCommand", REMOVE_COMMAND, vec![O(c), held], Pushed::Nothing),
        (
            "RemoveCommandByIndex",
            REMOVE_COMMAND_BY_INDEX,
            vec![O(c), I(1)],
            Pushed::Nothing,
        ),
        (
            "ClearCurrentCommand",
            CLEAR_CURRENT_COMMAND,
            vec![O(c)],
            Pushed::Nothing,
        ),
        ("ClearAllCommands", CLEAR_ALL_COMMANDS, vec![O(c), I(1)], Pushed::Int),
        (
            "ClearCurrentCommand, nothing under way",
            CLEAR_CURRENT_COMMAND,
            vec![O(c)],
            Pushed::Nothing,
        ),
    ];
    for (case, command, args, pushed) in cases {
        let stack = stack_after(&mut s, c, command, &args);
        assert_eq!(stack.first(), Some(&I(BELOW)), "{case}: the value below is left");
        let got = match &stack[1..] {
            [] => Pushed::Nothing,
            [I(_)] => Pushed::Int,
            [Value::Engine(Engine { kind: COMMAND, .. })] => Pushed::Command,
            other => panic!("{case}: {other:?}"),
        };
        assert_eq!(got, pushed, "{case}");
    }
}

/// When RemoveCommand names the command under way's number, the command queue shall immediately end it as a hard clear
/// does, with -2 and its event queued, and leave the queue, a copy of it there included.
/// [CCObject::ForScript_RemoveCommand 0x0073C9E0: 0x0073CA00, 0x0073CA0D; REMOVECOMMAND 0x0066EB20: 0x0066EB7A]
#[test]
fn remove_command_ends_the_command_under_way_as_a_hard_clear_and_looks_no_further() {
    /// The commands under way RemoveCommand names.
    #[derive(Clone, Copy, Debug)]
    enum Named {
        /// A wait, a copy of it queued behind.
        Wait,
        /// A wait queued static, a copy of it queued behind.
        StaticWait,
        /// A draw of weapons, which a soft clear leaves.
        Draw,
        /// A Fly (static from its constructor) queued with bStatic 0.
        PlainFly,
        /// The same Fly queued with bStatic 1.
        StaticFly,
    }
    // (case, the command under way, its type, ended)
    const CASES: [(&str, Named, i32, bool); 5] = [
        ("a wait ends, its copy stays queued", Named::Wait, WAIT, true),
        ("a static wait stays, its copy too", Named::StaticWait, WAIT, false),
        ("a draw of weapons ends", Named::Draw, SHEATHING, true),
        ("a Fly queued not static ends", Named::PlainFly, FLY, true),
        ("a Fly queued static stays", Named::StaticFly, FLY, false),
    ];
    for (case, named, kind, ends) in CASES {
        let (mut s, c) = alone();
        let copies = match named {
            Named::Wait | Named::StaticWait => {
                let wait = s.wait(c, 5.0);
                let is_static = i32::from(matches!(named, Named::StaticWait));
                s.add(c, &wait, 0, is_static, 0);
                s.add(c, &wait, 0, is_static, 0);
                vec![data_of(&wait).id]
            }
            Named::Draw => {
                s.drawing(c);
                Vec::new()
            }
            Named::PlainFly | Named::StaticFly => {
                let flight = fly(&mut s, c);
                s.add(c, &flight, 0, i32::from(matches!(named, Named::StaticFly)), 0);
                Vec::new()
            }
        };
        if !matches!(named, Named::Draw) {
            s.w.start_next(c, &crate::game::NoTables);
        }
        assert_eq!(s.current(c), kind, "{case}: under way");
        s.queued();
        let under_way = s.cmd(c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
        assert_eq!(s.cmd(c, REMOVE_COMMAND, &[O(c), under_way]), [], "{case}");
        assert_eq!(s.current(c) == 0, ends, "{case}");
        assert_eq!(queue_ids(&mut s, c), copies, "{case}: the queue not looked at");
        let ended: &[(i32, i32)] = if ends { &[(kind, CLEARED)] } else { &[] };
        assert_eq!(s.completes(c), ended, "{case}");
        assert_eq!(
            s.previous(c),
            if ends { kind } else { 0 },
            "{case}: the previous command"
        );
    }
}

/// When RemoveCommand names a queued command's number, the command queue shall immediately take out the first queued
/// command with it, static or not, with no event, the rest kept in order.
/// [CCObject::ForScript_RemoveCommand 0x0073C9E0: 0x0073CA36, 0x0073CA65]
#[test]
fn remove_command_takes_the_first_queued_match_out_silently() {
    /// The command RemoveCommand is handed.
    #[derive(Clone, Copy, Debug)]
    enum Named {
        /// The n-th of the waits made (1000, 2000, 3000, 4000 ms).
        Made(usize),
        /// The null command (GetCurrentCommand of an idle creature).
        Null,
    }
    // (case, the waits queued by their index among those made, each with its bStatic, the one named, the queue after)
    struct Case(&'static str, &'static [(usize, i32)], Named, &'static [i32]);
    const CASES: [Case; 6] = [
        Case(
            "the first of two copies goes",
            &[(0, 0), (1, 0), (0, 0), (2, 0)],
            Named::Made(0),
            &[2000, 1000, 3000],
        ),
        Case(
            "the last goes",
            &[(0, 0), (1, 0), (2, 0)],
            Named::Made(2),
            &[1000, 2000],
        ),
        Case("a static one goes", &[(0, 1), (1, 0)], Named::Made(0), &[2000]),
        Case(
            "a number matching nothing changes nothing",
            &[(0, 0), (1, 0)],
            Named::Made(3),
            &[1000, 2000],
        ),
        Case(
            "a null command changes nothing",
            &[(0, 0), (1, 0)],
            Named::Null,
            &[1000, 2000],
        ),
        Case("an empty queue: nothing", &[], Named::Made(0), &[]),
    ];
    for Case(case, queued, named, after) in CASES {
        let (mut s, c) = waits(&[9000], true);
        let made: Vec<Value> = [1000, 2000, 3000, 4000]
            .iter()
            .map(|&ms| wait_ms(&mut s, c, ms))
            .collect();
        for &(i, is_static) in queued {
            s.add(c, &made[i], 0, is_static, 0);
        }
        s.queued();
        let command = match named {
            Named::Made(i) => made[i].clone(),
            Named::Null => Value::Engine(Engine::null(COMMAND)),
        };
        assert_eq!(s.cmd(c, REMOVE_COMMAND, &[O(c), command]), [], "{case}");
        assert_eq!(queue_ms(&mut s, c), after, "{case}");
        assert_eq!(
            under_way_ms(&mut s, c),
            Some(9000),
            "{case}: the command under way stays"
        );
        assert_eq!(s.previous(c), 0, "{case}: no previous command");
        assert!(s.queued().is_empty(), "{case}: no event");
    }
}

/// When RemoveCommandByIndex is called, the command queue shall immediately take out, with no event, the queued command
/// at the index's low 16 bits counted from 0 at the queue's front, the rest kept in order.
/// [CCObject::ForScript_RemoveCommandByIndex 0x0073CA90: 0x0073CAA4, 0x0073CABF, 0x0073CAF6]
#[test]
fn remove_command_by_index_takes_out_the_nth_waiting_command_silently() {
    // (case, the waits given, the first under way after a step, the index, the queue after)
    struct Case(&'static str, &'static [i32], bool, i32, &'static [i32]);
    const CASES: [Case; 9] = [
        Case(
            "0 is the queue's front, not the command under way",
            &[1000, 2000, 3000],
            true,
            0,
            &[3000],
        ),
        Case(
            "the third alone goes",
            &[1000, 2000, 3000, 4000],
            false,
            2,
            &[1000, 2000, 4000],
        ),
        Case(
            "the second alone goes",
            &[1000, 2000, 3000, 4000],
            false,
            1,
            &[1000, 3000, 4000],
        ),
        Case("the length is past the end", &[1000, 2000], false, 2, &[1000, 2000]),
        Case("further past the end", &[1000, 2000], false, 3, &[1000, 2000]),
        Case("an empty queue", &[], false, 0, &[]),
        Case(
            "-1 is 65535, past the end",
            &[1000, 2000, 3000],
            false,
            -1,
            &[1000, 2000, 3000],
        ),
        Case("65537 is 1", &[1000, 2000, 3000], false, 65537, &[1000, 3000]),
        Case("65536 is 0", &[1000, 2000, 3000], false, 65536, &[2000, 3000]),
    ];
    for Case(case, given, step, index, after) in CASES {
        let (mut s, c) = waits(given, step);
        s.queued();
        let before = under_way_ms(&mut s, c);
        assert_eq!(s.cmd(c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(index)]), [], "{case}");
        assert_eq!(queue_ms(&mut s, c), after, "{case}");
        assert_eq!(under_way_ms(&mut s, c), before, "{case}: the command under way stays");
        assert_eq!(s.previous(c), 0, "{case}: not the previous command");
        assert!(s.queued().is_empty(), "{case}: no event");
    }
}

/// When GetCommandByIndex is called, the script command shall immediately answer the queued command at the index's low
/// 16 bits counted from 0 at the queue's front, or the null command past the end. [GETCOMMANDBYINDEX 0x0065BFA0;
/// CCObject::GetCommandByIndex 0x0073C6D0: 0x0073C6E5, 0x0073C70B, 0x0073C719]
#[test]
fn get_command_by_index_answers_the_nth_waiting_command() {
    // (case, the waits given, the first under way after a step, the index, the wait answered (None: the null command))
    struct Case(&'static str, &'static [i32], bool, i32, Option<i32>);
    const CASES: [Case; 9] = [
        Case("0 is the front", &[1000, 2000, 3000], false, 0, Some(1000)),
        Case("1 the second", &[1000, 2000, 3000], false, 1, Some(2000)),
        Case("2 the third", &[1000, 2000, 3000], false, 2, Some(3000)),
        Case("the length is past the end", &[1000, 2000, 3000], false, 3, None),
        Case(
            "0 is the queue's front, not the command under way",
            &[1000, 2000],
            true,
            0,
            Some(2000),
        ),
        Case("an empty queue", &[], false, 0, None),
        Case("-1 is 65535, past the end", &[1000, 2000], false, -1, None),
        Case("65536 is 0", &[1000, 2000], false, 65536, Some(1000)),
        Case("65537 is 1", &[1000, 2000], false, 65537, Some(2000)),
    ];
    for Case(case, given, step, index, answer) in CASES {
        let (mut s, c) = waits(given, step);
        let ids = queue_ids(&mut s, c);
        let v = s.cmd(c, GET_COMMAND_BY_INDEX, &[O(c), I(index)]).remove(0);
        match answer {
            None => assert_eq!(s.type_of(c, v), 0, "{case}"),
            Some(ms) => {
                let id = data_of(&v).id;
                assert!(ids.contains(&id), "{case}: the queued command's own number");
                assert_eq!(int_0(&mut s, c, v), ms, "{case}");
            }
        }
    }
}

/// When GetCommandQueueSize is called, the script command shall immediately answer the number of commands waiting in
/// the queue, the command under way not counted. [GETCOMMANDQUEUESIZE 0x0066D1C0: 0x0066D1FC; StartNextCommand
/// 0x0073C7D0]
#[test]
fn get_command_queue_size_counts_the_waiting_commands() {
    // (case, the waits given, the first under way after a step, the answer)
    const CASES: [(&str, usize, bool, i32); 5] = [
        ("none", 0, false, 0),
        ("one", 1, false, 1),
        ("three", 3, false, 3),
        ("two, the first under way", 2, true, 1),
        ("one, under way", 1, true, 0),
    ];
    for (case, n, step, size) in CASES {
        let (mut s, c) = waits(&vec![1000; n], step);
        assert_eq!(s.cmd(c, GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(size)], "{case}");
    }
}

/// When GetCurrentCommand is called, the script command shall immediately answer the command under way, its number and
/// arguments, or the null command while none is under way, whatever is queued. [GETCURRENTCOMMAND 0x0065BEF0;
/// CCObject::GetCurrentCommand 0x0073C5F0; CCObject::GetCurrentCommandType 0x0073C600: 0x0073C606]
#[test]
fn get_current_command_answers_the_command_under_way() {
    // (case, the waits given, steps run, the wait answered (None: the null command))
    const CASES: [(&str, &[i32], usize, Option<i32>); 4] = [
        ("nothing given", &[], 0, None),
        ("two queued, none begun", &[1000, 2000], 0, None),
        ("the first of two begun", &[1000, 2000], 1, Some(1000)),
        (
            "a wait of 0 ms ended at the next step, nothing behind it",
            &[0],
            2,
            None,
        ),
    ];
    for (case, given, steps, answer) in CASES {
        let (mut s, c) = waits(given, false);
        s.frames(steps);
        let v = s.cmd(c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
        let kind = answer.map_or(0, |_| WAIT);
        assert_eq!(s.type_of(c, v.clone()), kind, "{case}");
        assert_eq!(
            current_command_type(&s.w, c),
            kind,
            "{case}: the engine's readers see the same"
        );
        if let Some(ms) = answer {
            let under_way = s.w.orders(c).unwrap().current.as_ref().map(|q| q.id);
            assert_eq!(Some(data_of(&v).id), under_way, "{case}: its own number");
            assert_eq!(int_0(&mut s, c, v), ms, "{case}");
        }
    }
    let (mut s, _) = alone();
    let p = s.w.add(ObjectType::Placeable, "p", "p", s.area, Vec3::ZERO);
    assert_eq!(current_command_type(&s.w, p), 0, "a placeable with none");
}

/// When GetPreviousCommand is called, the script command shall immediately answer the command that ended last on the
/// object, or the null command before any end; a command under way is no previous command.
/// [GETPREVIOUSCOMMAND 0x0065BE80; CCObject::GetPreviousCommand 0x0073C5E0; CCObject::SetCurrentCommand 0x0073CB20]
#[test]
fn get_previous_command_answers_the_last_ended_command() {
    let (mut s, c) = alone();
    assert_eq!(s.previous(c), 0, "no end yet");
    let wait = wait_ms(&mut s, c, 1500);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    assert_eq!(s.previous(c), 0, "a command under way, none ended");
    s.clear(c, true);
    let previous = s.cmd(c, GET_PREVIOUS_COMMAND, &[O(c)]).remove(0);
    assert_eq!(s.type_of(c, previous.clone()), WAIT, "a cleared wait");
    assert_eq!(int_0(&mut s, c, previous), 1500, "with its arguments");
    s.drawing(c);
    assert_eq!(s.previous(c), WAIT, "the wait while the draw is under way");
    s.clear(c, true);
    assert_eq!(s.previous(c), SHEATHING, "a later end replaces it");
    // A placeable's command, ended by a clear.
    let p = s.w.add(ObjectType::Placeable, "p", "p", s.area, Vec3::ZERO);
    let placeable_wait = s.wait(c, 1.0);
    s.add(p, &placeable_wait, 0, 0, 0);
    s.w.start_next(p, &crate::game::NoTables);
    s.cmd(c, CLEAR_CURRENT_COMMAND, &[O(p)]);
    assert_eq!(s.previous(p), WAIT, "a placeable's end");
}

/// When SetCommandResult is called, the object shall immediately hold the int given as its command result word,
/// negative or not, the last write kept. [SETCOMMANDRESULT 0x0065C0B0: 0x0065C0FC]
#[test]
fn set_command_result_writes_the_objects_result_word() {
    const RESULTS: [(&str, i32); 4] = [("7", 7), ("a negative", -3), ("0", 0), ("the least int", i32::MIN)];
    let (mut s, c) = alone();
    for (case, result) in RESULTS {
        assert_eq!(s.cmd(c, SET_COMMAND_RESULT, &[O(c), I(result)]), [], "{case}");
        assert_eq!(s.w.orders(c).unwrap().command_result, result, "{case}");
    }
}

/// commands.gda with a move to a location respecting hold position and a wait not (`RespectHoldPosition`).
const HOLD_ROWS: Tables = Tables {
    ints: &[
        (crate::tables::commands::ID, "RespectHoldPosition", MOVE_TO_LOCATION, 1),
        (crate::tables::commands::ID, "RespectHoldPosition", WAIT, 0),
    ],
    ..Tables::NONE
};

/// An active party member running its own move to a location, the party's HoldPositions set: held.
fn held_member() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_follower_state(&mut w, c, ACTIVE);
    let mv = CommandData {
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    };
    w.add_command(c, mv);
    w.start_next(c, &crate::game::NoTables);
    w.party_state_mut().hold = true;
    (w, c)
}

/// The command under way on `c` made the player's order.
fn players_order(w: &mut World, c: u32) {
    if let Some(command) = w.orders_mut(c).and_then(|o| o.current.as_mut()) {
        command.player_issued = true;
    }
}

/// Effects on `c` whose flags disable movement.
fn disable_movement(w: &mut World, c: u32) {
    w.effects_mut(c).unwrap().push(crate::game::effects::EffectData {
        flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
        ..crate::game::effects::EffectData::default()
    });
}

/// Whenever a creature's effects disable movement, or it is a party member running its own command whose type
/// commands.gda marks RespectHoldPosition under the party's HoldPositions, the hold-position check shall answer held.
/// [CSSubActionHandler::MoveBlockedByHoldPosition 0x007A2AE0: 0x007A2AE8..0x007A2B56; Command::RespectsHoldPosition
/// 0x007420F0]
#[test]
fn hold_position_holds_movement_disabled_or_a_party_members_own_command() {
    /// A command type commands.gda has no row for here.
    const NO_ROW: i32 = 200;
    // (case, what is changed from a held party member's own move, the table given, held)
    type Change = fn(&mut World, u32);
    let cases: [(&str, Change, bool, bool); 12] = [
        ("a party member's own move under HoldPositions", |_, _| {}, true, true),
        (
            "movement disabled by effects, also out of the party with nothing under way",
            |w, c| {
                disable_movement(w, c);
                set_follower_state(w, c, AVAILABLE);
                w.orders_mut(c).unwrap().current = None;
                w.party_state_mut().hold = false;
            },
            false,
            true,
        ),
        (
            "an effect without the movement flag, out of the party",
            |w, c| {
                set_follower_state(w, c, AVAILABLE);
                w.effects_mut(c).unwrap().push(crate::game::effects::EffectData {
                    flags: crate::game::effects::FLAG_DISABLE_COMBAT,
                    ..crate::game::effects::EffectData::default()
                });
            },
            true,
            false,
        ),
        (
            "no command under way",
            |w, c| w.orders_mut(c).unwrap().current = None,
            true,
            false,
        ),
        ("the player's order", |w, c| players_order(w, c), true, false),
        (
            "out of the party",
            |w, c| set_follower_state(w, c, AVAILABLE),
            true,
            false,
        ),
        (
            "no party, the hold flag still set",
            |w, _| {
                let party = w.party();
                w.destroy(party);
            },
            true,
            false,
        ),
        (
            "HoldPositions off",
            |w, _| w.party_state_mut().hold = false,
            true,
            false,
        ),
        (
            "a type whose row is 0",
            |w, c| w.orders_mut(c).unwrap().current.as_mut().unwrap().kind = WAIT,
            true,
            false,
        ),
        (
            "a type with no row",
            |w, c| w.orders_mut(c).unwrap().current.as_mut().unwrap().kind = NO_ROW,
            true,
            false,
        ),
        ("no commands.gda", |_, _| {}, false, false),
        ("held twice over: effects too", disable_movement, true, true),
    ];
    for (case, change, table, held) in cases {
        let (mut w, c) = held_member();
        change(&mut w, c);
        let data: &dyn crate::world::game::Data = if table { &HOLD_ROWS } else { &crate::game::NoTables };
        assert_eq!(move_blocked_by_hold_position(&w, data, c), held, "{case}");
        assert_eq!(
            move_blocked_by_hold_position(&w, data, c),
            held,
            "{case}: asked again, the same"
        );
    }
    let (w, c) = held_member();
    assert!(
        is_active_party_member(&w, c) && w.party_state().hold,
        "asking changes nothing"
    );
}

/// Whenever hold position holds a creature, the move's sub-action shall immediately answer -8 in place of 0 or 2, and
/// pass any other answer through. [CSSubActionHandler::FilterMoveResult 0x007A3190: 0x007A3195, 0x007A3199, 0x007A31AA,
/// 0x007A31B1]
#[test]
fn hold_position_turns_a_held_moves_going_on_into_minus_8() {
    // (case, held, the move update's answer, what the sub-action answers)
    const CASES: [(&str, bool, i32, i32); 8] = [
        ("held, going on", true, 0, DISABLED),
        ("held, 2", true, 2, DISABLED),
        ("held, done", true, 1, 1),
        ("held, a failure", true, FAILED, FAILED),
        ("held, 3", true, 3, 3),
        ("not held, going on", false, 0, 0),
        ("not held, 2", false, 2, 2),
        ("not held, done", false, 1, 1),
    ];
    for (case, held, answer, filtered) in CASES {
        let (mut w, c) = held_member();
        w.party_state_mut().hold = held;
        assert_eq!(filter_move_result(&w, &HOLD_ROWS, c, answer), filtered, "{case}");
    }
}

/// When an ability is taken from a creature, the command queue shall immediately drop each queued UseAbility of it,
/// silently, and keep the command under way and the other commands in their order.
/// [CCCreatureStats::RemoveQueuedAbilityCommands 0x0071E0D0: 0x0071E144, 0x0071E153; CCCreatureStats::RemoveAbility
/// 0x0071EF00: 0x0071F12C]
#[test]
fn removing_an_ability_drops_its_queued_uses() {
    /// The ability taken.
    const TAKEN: i32 = 7;
    // (case, the command under way (type, int 0), the queue (type, int 0), the queue after)
    struct Case(
        &'static str,
        Option<(i32, i32)>,
        &'static [(i32, i32)],
        &'static [(i32, i32)],
    );
    const CASES: [Case; 5] = [
        Case(
            "every use of it goes",
            None,
            &[(USE_ABILITY, 7), (USE_ABILITY, 7), (USE_ABILITY, 7)],
            &[],
        ),
        Case(
            "another ability's use stays",
            None,
            &[(USE_ABILITY, 9), (USE_ABILITY, 7)],
            &[(USE_ABILITY, 9)],
        ),
        Case(
            "another type with the same int stays",
            None,
            &[(WAIT, 7), (ATTACK, 7)],
            &[(WAIT, 7), (ATTACK, 7)],
        ),
        Case(
            "the use under way stays",
            Some((USE_ABILITY, 7)),
            &[(USE_ABILITY, 7)],
            &[],
        ),
        Case(
            "the rest keep their order",
            None,
            &[
                (USE_ABILITY, 7),
                (USE_ABILITY, 9),
                (WAIT, 7),
                (USE_ABILITY, 7),
                (USE_ABILITY, 3),
            ],
            &[(USE_ABILITY, 9), (WAIT, 7), (USE_ABILITY, 3)],
        ),
    ];
    for Case(case, under_way, queue, after) in CASES {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let of = |(kind, int): (i32, i32)| CommandData {
            kind,
            ints: vec![int],
            ..CommandData::default()
        };
        for &q in queue {
            assert!(queue_command_back(&mut w, c, of(q), 0), "{case}");
        }
        w.orders_mut(c).unwrap().current = under_way.map(of);
        let _ = w.take_due_for_test();
        w.remove_queued_ability_commands(c, TAKEN);
        let o = w.orders(c).unwrap();
        let left: Vec<(i32, i32)> = o.commands.iter().map(|q| (q.kind, q.ints[0])).collect();
        assert_eq!(left, after, "{case}");
        assert_eq!(
            o.current.as_ref().map(|q| (q.kind, q.ints[0])),
            under_way,
            "{case}: the command under way"
        );
        assert!(w.take_due_for_test().is_empty(), "{case}: no event");
    }
}
