//! The combat page's requirements: a creature's combat state, and what a change of it does inside `SetCombatState`
//! (`CCCreature::SetCombatState` 0x006AE0A0, `EnterCombat` 0x006ABA40, `LeaveCombat` 0x006ABBF0).

use super::*;
use crate::game::combat::combat_data::{CombatState, DrawnHand};
use crate::game::combat::combat_state::{
    BodyChange, ENTER, EXIT, OVERLAY_DRAW, OVERLAY_SHEATHE, combat_trees_at_load, weapon_command,
};
use crate::game::commands::{CommandData, PLAY_ANIMATION, SHEATHING, WAIT};
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, COMMAND_WAIT, GET_COMBAT_STATE, SET_COMBAT_STATE,
};

/// Fixture: the apr_base row of a humanoid's look, whose `CombatModelTree` names combat_humanoid (`ForScript_IsHumanoid`
/// 0x006A25A0, [`combat_humanoid`](crate::game::combat::attack::deathblow_start::combat_humanoid)); a beast's look is a
/// row with none.
const HUMANOID_LOOK: i32 = 7;
/// The install's apr_base as far as the combat state reads it: the humanoid's look and no other.
const LOOKS: Tables = Tables {
    ints: &[],
    floats: &[],
    strings: &[(
        crate::TABLE_APPEARANCE,
        "CombatModelTree",
        HUMANOID_LOOK,
        "combat_humanoid",
    )],
};

/// The look of a humanoid, or of a beast.
fn look(humanoid: bool) -> i32 {
    if humanoid { HUMANOID_LOOK } else { 0 }
}

/// SetCombatState(`c`, `to`) run by `caller` over the install's apr_base ([`LOOKS`]).
fn set_combat_state(w: &mut World, caller: u32, c: u32, to: i32) {
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(to)),
            Op::Const(O(c)),
            Op::Action {
                command: SET_COMBAT_STATE,
                args: 2,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&LOOKS);
    machine.run(&script, &mut f).unwrap();
}

/// A creature as a change finds it.
#[derive(Clone, Copy)]
struct Before {
    humanoid: bool,
    drawn: bool,
    keeps_drawn: bool,
    /// A command under way.
    busy: bool,
    /// Its movement controller's state +0xB20 not 0.
    moving: bool,
}

const BEAST: Before = Before {
    humanoid: false,
    drawn: false,
    keeps_drawn: false,
    busy: false,
    moving: false,
};
const HUMAN: Before = Before {
    humanoid: true,
    ..BEAST
};
const ARMED: Before = Before { drawn: true, ..HUMAN };

/// The creature made as `before`, its combat state `from`, attacking id 7, one Wait queued; then a script's
/// SetCombatState(`to`). Answers the world and the creature.
fn changed(before: Before, from: i32, to: i32) -> (World, u32) {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = look(before.humanoid);
    let x = w.get_mut(c).unwrap();
    crate::test_support::creature_data_mut(x)
        .combat
        .set_state(CombatState::from_script(from));
    crate::test_support::creature_data_mut(x)
        .combat
        .set_weapons_drawn(before.drawn, DrawnHand::Main);
    crate::test_support::creature_data_mut(x)
        .combat
        .set_keeps_weapons_drawn(before.keeps_drawn);
    crate::test_support::creature_data_mut(x).movement_state = u8::from(before.moving);
    crate::test_support::creature_data_mut(x)
        .combat
        .set_attack_target(Some(7));
    if before.busy {
        w.orders_mut(c).unwrap().current = Some(command(WAIT));
    }
    w.add_command(c, command(WAIT));
    let hero = w.hero();
    set_combat_state(&mut w, hero, c, to);
    (w, c)
}

/// A command of `kind` and nothing else.
fn command(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// The commands queued on `c` but the Wait, as (kind, int 0).
fn queued_but_wait(w: &World, c: u32) -> Vec<(i32, i32)> {
    queued(w, c).into_iter().filter(|(kind, _)| *kind != WAIT).collect()
}

/// What `c`'s body was asked, in order.
fn body(w: &World, c: u32) -> Vec<BodyChange> {
    w.combat_body.iter().filter(|(o, _)| *o == c).map(|(_, b)| *b).collect()
}

const DRAW: &[(i32, i32)] = &[(SHEATHING, 1)];
const SHEATHE: &[(i32, i32)] = &[(SHEATHING, 0)];
const ENTER_ROW: &[(i32, i32)] = &[(PLAY_ANIMATION, ENTER)];
const EXIT_ROW: &[(i32, i32)] = &[(PLAY_ANIMATION, EXIT)];
const NONE: &[(i32, i32)] = &[];
const COMBAT_TREES: BodyChange = BodyChange::Trees(true);
const EXPLORE_TREES: BodyChange = BodyChange::Trees(false);
const DRAW_OVER_WALK: BodyChange = BodyChange::Overlay {
    row: OVERLAY_DRAW,
    unless: [ENTER, OVERLAY_SHEATHE],
};
const SHEATHE_OVER_WALK: BodyChange = BodyChange::Overlay {
    row: OVERLAY_SHEATHE,
    unless: [EXIT, OVERLAY_DRAW],
};

/// A change's case: (name, the creature, from, to, the commands queued, the body's changes in order).
struct Change(
    &'static str,
    Before,
    i32,
    i32,
    &'static [(i32, i32)],
    &'static [BodyChange],
);

/// When a script sets a combat state other than the one held, the creature shall immediately queue the draw, the
/// sheathe or the beast's row, or ask its body for an overlay or trees, as it stands. [SetCombatState 0x006AE0A0,
/// EnterCombat 0x006ABA40, LeaveCombat 0x006ABBF0]
#[test]
fn a_change_of_combat_state_readies_the_body_inside_the_call() {
    let busy_beast = Before { busy: true, ..BEAST };
    let busy_human = Before { busy: true, ..HUMAN };
    let walking_human = Before { moving: true, ..HUMAN };
    let moving_human = Before {
        moving: true,
        ..busy_human
    };
    let moving_armed = Before { moving: true, ..ARMED };
    let busy_armed = Before { busy: true, ..ARMED };
    let kept = Before {
        keeps_drawn: true,
        ..ARMED
    };
    #[rustfmt::skip]
    let cases = [
        Change("an idle beast plays its enter, nothing more (0x006ABBC9)", BEAST, 0, 1, ENTER_ROW, &[]),
        Change("a busy beast gets the combat trees (0x006ABB73)", busy_beast, 0, 1, NONE, &[COMBAT_TREES]),
        Change("an idle sheathed humanoid draws, then the trees", HUMAN, 0, 1, DRAW, &[COMBAT_TREES]),
        Change("a moving sheathed one draws over its walk", moving_human, 0, 1, NONE, &[DRAW_OVER_WALK, COMBAT_TREES]),
        Change("a busy sheathed humanoid standing gets the trees alone", busy_human, 0, 1, NONE, &[COMBAT_TREES]),
        Change("an armed humanoid gets the trees alone", moving_armed, 0, 1, NONE, &[COMBAT_TREES]),
        Change("an idle beast plays its exit, nothing more (0x006ABD8C)", BEAST, 1, 0, EXIT_ROW, &[]),
        Change("a busy beast gets the explore trees (0x006ABD36)", busy_beast, 1, 0, NONE, &[EXPLORE_TREES]),
        Change("a template that keeps its weapons drawn does nothing more (0x006ABC3B)", kept, 1, 0, NONE, &[]),
        Change("an armed humanoid standing sheathes, no trees", busy_armed, 1, 0, SHEATHE, &[]),
        Change("an armed idle humanoid queues the sheathe", ARMED, 1, 2, SHEATHE, &[]),
        Change("an armed humanoid on the move sheathes over its walk", moving_armed, 1, 0, NONE, &[SHEATHE_OVER_WALK]),
        Change("a sheathed humanoid gets the explore trees (0x006ABDA4)", walking_human, 1, 2, NONE, &[EXPLORE_TREES]),
        Change("a change between two values neither 1 runs the leave", busy_human, 2, 0, NONE, &[EXPLORE_TREES]),
        Change("the value held does nothing (0x006AE0B0)", ARMED, 2, 2, NONE, &[]),
        Change("1 again does nothing", HUMAN, 1, 1, NONE, &[]),
    ];
    for Change(case, before, from, to, commands, changes) in cases {
        let (w, c) = changed(before, from, to);
        assert_eq!(queued_but_wait(&w, c), commands, "{case}: the queue");
        assert_eq!(body(&w, c), changes, "{case}: the body");
    }
}

/// When a script sets a combat state other than 1 over another value, the creature shall immediately have no attack
/// target. [LeaveCombat 0x006ABBF0]
#[test]
fn the_leave_makes_the_attack_target_none() {
    // (case, from, to, the target kept)
    let cases = [
        ("the leave from 1", 1, 0, false),
        ("the leave to 2", 1, 2, false),
        ("the leave from 2 to 0", 2, 0, false),
        ("the enter keeps it", 0, 1, true),
        ("the value held keeps it", 1, 1, true),
        ("a value held other than 1 keeps it", 2, 2, true),
    ];
    for (case, from, to, kept) in cases {
        let (w, c) = changed(HUMAN, from, to);
        let target = crate::test_support::creature_data(w.get(c).unwrap())
            .combat
            .attack_target();
        assert_eq!(target == Some(7), kept, "{case}");
        assert!(kept || target.is_none(), "{case}");
    }
}

/// When a script sets a creature's combat state, the combat record shall immediately answer GetCombatState the int as
/// set, stored raw. [SetCombatState 0x006AE0A0, GetCombatState]
#[test]
fn a_script_reads_back_the_combat_state_as_it_set_it() {
    for value in [0, 1, 2, -7] {
        let (mut w, c) = changed(HUMAN, 0, value);
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(value)], "{value}");
    }
}

/// Whenever a creature's combat state is 1, and only then, the creature shall be in combat. [IsInCombat 0x006A2580]
#[test]
fn only_the_combat_state_1_is_in_combat() {
    for (value, in_combat) in [(0, false), (1, true), (2, false), (-7, false)] {
        let (w, c) = changed(HUMAN, 0, value);
        assert_eq!(crate::game::approach::is_in_combat(&w, c), in_combat, "{value}");
        let state = CombatState::from_script(value);
        assert_eq!(
            (state.is_in_combat(), state.is_out()),
            (in_combat, value == 0),
            "{value}"
        );
    }
}

/// When a script sets the combat state several times, the creature shall immediately run the enter or the leave at each
/// change, in the order set, and nothing for a value held. [SetCombatState 0x006AE0A0, 0x006AE0B7]
#[test]
fn each_change_runs_the_enter_or_the_leave_in_the_order_set() {
    /// Fixture: a combat state other than 0 and 1.
    const OTHER: i32 = 2;
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    // A humanoid, sheathed, with a command under way: the enter asks the combat trees, each leave the explore trees.
    w.model_state_mut(c).unwrap().appearance = HUMANOID_LOOK;
    w.orders_mut(c).unwrap().current = Some(command(WAIT));
    for value in [1, 0, 0, OTHER] {
        set_combat_state(&mut w, c, c, value);
    }
    assert_eq!(body(&w, c), [COMBAT_TREES, EXPLORE_TREES, EXPLORE_TREES]);
}

/// When an idle creature enters combat, the creature shall immediately put a beast's static enter row in front of its
/// queue and a humanoid's draw at its back, a queued command not counting as begun. [EnterCombat 0x006ABA40:
/// QueueNewCommand 0x006ABBC9, 0x006ABB0F; GetCurrentCommandType 0x0073C600 at 0x006ABA8F]
#[test]
fn the_enter_plays_in_front_and_the_draw_waits_its_turn() {
    // (case, humanoid, a script's Wait queued first, the queue's kinds after)
    #[rustfmt::skip]
    let cases = [
        ("a beast with nothing queued", false, false, &[PLAY_ANIMATION][..]),
        ("a beast with a command queued", false, true, &[PLAY_ANIMATION, WAIT][..]),
        ("a humanoid with nothing queued", true, false, &[SHEATHING][..]),
        ("a humanoid with a command queued and not begun", true, true, &[WAIT, SHEATHING][..]),
    ];
    for (case, humanoid, waiting, kinds) in cases {
        let mut w = World::default();
        let c = in_area(&mut w, Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = look(humanoid);
        if waiting {
            let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
            call(&mut w, c, ADD_COMMAND, &[O(c), wait, I(0), I(0)]);
        }
        set_combat_state(&mut w, c, c, 1);
        let o = w.orders(c).unwrap();
        let queue: Vec<i32> = o.commands.iter().map(|q| q.kind).collect();
        assert_eq!(queue, kinds, "{case}");
        assert!(o.current.is_none(), "{case}: nothing begun inside the call");
        let made = o.commands.iter().find(|q| q.kind != WAIT).unwrap();
        if humanoid {
            assert!(
                made.silent && made.ints[0] == 1,
                "{case}: a draw with no COMMAND_COMPLETE"
            );
        } else {
            assert_eq!(
                (made.ints.clone(), made.is_static),
                (vec![ENTER, 0, 0, 1], true),
                "{case}"
            );
        }
    }
}

/// When a humanoid enters combat with a command under way or its weapons drawn, the creature shall never queue a draw.
/// [EnterCombat 0x006ABA40: 0x006ABA80, 0x006ABA8F]
#[test]
fn a_humanoid_busy_or_armed_queues_no_draw() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = HUMANOID_LOOK;
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), wait, I(0), I(0)]);
    assert!(
        w.start_next(c, &crate::game::NoTables).is_some(),
        "the creature's step starts the wait"
    );
    set_combat_state(&mut w, c, c, 1);
    assert!(w.orders(c).unwrap().commands.is_empty(), "busy");
    assert_eq!(w.orders(c).unwrap().current.as_ref().map(|q| q.kind), Some(WAIT));
    let d = in_area(&mut w, Vec3::ZERO);
    w.model_state_mut(d).unwrap().appearance = HUMANOID_LOOK;
    crate::test_support::creature_data_mut(w.get_mut(d).unwrap())
        .combat
        .set_weapons_drawn(true, DrawnHand::Both);
    set_combat_state(&mut w, d, d, 1);
    assert!(w.orders(d).unwrap().commands.is_empty(), "armed");
}

/// After a change of combat state, the creature's commands shall immediately keep through the script's hard clear none
/// of the draw or the sheathe the change queued, so a command queued after it is alone. [ForScript_ClearAllCommands
/// 0x0073C930, 0x0073C985; #521]
#[test]
fn a_hard_clear_after_the_change_frees_the_draw_or_the_sheathe() {
    // (case, the creature, from, to)
    let cases = [("the enter's draw", HUMAN, 0, 1), ("the leave's sheathe", ARMED, 1, 0)];
    for (case, before, from, to) in cases {
        let (mut w, c) = changed(before, from, to);
        assert!(!queued_but_wait(&w, c).is_empty(), "{case}: queued");
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]);
        assert!(w.orders(c).unwrap().commands.is_empty(), "{case}");
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
        call(&mut w, c, ADD_COMMAND, &[O(c), wait, I(0), I(0)]);
        let kinds: Vec<i32> = w.orders(c).unwrap().commands.iter().map(|q| q.kind).collect();
        assert_eq!(kinds, [WAIT], "{case}");
    }
}

/// When the creature queues a draw or a sheathe, the creature shall immediately give the command a delay of least +
/// rand() % (bound - least) ms, one draw, 0 to 100 ms or 1000 to 3000 ms, and no COMMAND_COMPLETE. [EnterCombat
/// 0x006ABA95..0x006ABABA, LeaveCombat 0x006ABCA1..0x006ABCC6]
#[test]
fn a_draw_waits_up_to_a_tenth_of_a_second_and_a_sheathe_one_to_three_seconds() {
    // (case, a draw, rand()'s answer, the delay)
    let cases = [
        ("a draw at the least", true, 0, 0),
        ("a draw's roll taken modulo 100", true, 12345, 45),
        ("a draw at rand()'s greatest", true, 0x7FFF, 67),
        ("a sheathe at the least", false, 0, 1000),
        ("a sheathe's roll taken modulo 2000", false, 12345, 1345),
        ("a sheathe at rand()'s greatest", false, 0x7FFF, 1767),
    ];
    for (case, draw, roll, delay) in cases {
        let c = weapon_command(draw, || roll);
        assert_eq!(
            (c.kind, c.ints.clone(), c.silent),
            (SHEATHING, vec![i32::from(draw), delay], true),
            "{case}"
        );
    }
    let mut stream = crate::random::Randoms::default();
    let mut once = stream;
    let want = once.crt_rand();
    let mut draws = 0;
    let c = weapon_command(false, || {
        draws += 1;
        stream.crt_rand()
    });
    assert_eq!((draws, c.ints[1]), (1, 1000 + (want % 2000) as i32));
    assert_eq!(stream, once, "the stream stepped once");
}

/// When a creature is loaded, the creature shall immediately take the combat trees if its combat state is 1, or if
/// its template keeps its weapons drawn and they are. [BuildModel 0x006BDC70, OnModelLoaded 0x006C04C0]
#[test]
fn a_creature_is_loaded_with_the_combat_trees_while_in_combat_or_kept_armed() {
    // (case, its combat state, keeps its weapons drawn, drawn, the combat trees)
    #[rustfmt::skip]
    let cases = [
        ("in combat", CombatState::InCombat, false, false, true),
        ("a state of 2 with drawn weapons", CombatState::from_script(2), false, true, false),
        ("out of combat, kept armed and armed", CombatState::Out, true, true, true),
        ("out of combat, kept armed and sheathed", CombatState::Out, true, false, false),
    ];
    for (case, state, keeps, drawn, combat) in cases {
        assert_eq!(combat_trees_at_load(state, keeps, drawn), combat, "{case}");
    }
}
