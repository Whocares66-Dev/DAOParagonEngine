//! The attack's requirements: COMMAND_PENDING, the scripts' say in a swing, a shot and an attack's turn
//! (`SignalAttackPending` 0x006A4000, `ShotPending` 0x007A6490, `AttackPendingTurn` 0x007A3460), and a forced result.

use super::*;
use crate::game::combat::attack::swing::{attack_pending, forced_result, swing_key};
use crate::game::combat::attack::tests_support::{
    command_result as result_is, fight as scripted, pending, pending_ran, shot, turn, turn_scene,
};
use crate::game::combat::combat_data::WeaponStyle;
use crate::scripting::event_types::command_pending;

/// The attack command's type, as COMMAND_PENDING of an attack's turn gives it in int 0.
const ATTACK_TYPE: i32 = ATTACK;
/// Frames enough for a shooter in range to draw standing and turn before its shot.
const FRAMES_TO_THE_SHOT: usize = 40;

/// The attacker's script's record of COMMAND_PENDING: its type, ints 0 and 1, creator, objects 0 and 1.
fn recorded(w: &World, o: u32) -> (Option<i32>, Option<i32>, Option<i32>, [Option<u32>; 3]) {
    let l = &w.script_state(o).unwrap().locals;
    let object = |name: &str| l.objects.get(name).copied();
    (
        l.ints.get("kind").copied(),
        l.ints.get("i0").copied(),
        l.ints.get("i1").copied(),
        [object("creator"), object("o0"), object("o1")],
    )
}

/// When a swing with no forced result first runs, the attack command shall do in this order: run COMMAND_PENDING (35)
/// on the attacker's script, once, then begin the swing's clip, within one step. [Swing 0x007A87C0, 0x007A8949;
/// SignalAttackPending 0x006A4000]
#[test]
fn a_swings_command_pending_runs_before_its_clip_begins() {
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    for _ in 0..MOST_FRAMES {
        let before = s.ran(a, command_pending::KIND);
        s.frame(FRAME_MS);
        if !s.fighters[&a].played.is_empty() {
            assert_eq!(before, 0, "the event and the clip's start are of one step");
            break;
        }
    }
    assert_eq!(s.fighters[&a].played, [ATTACK_SWING]);
    assert_eq!(s.ran(a, command_pending::KIND), 1);
}

/// When a swing or a shot signals its pending, the attack command shall immediately run COMMAND_PENDING on the
/// attacker's script: ints 1 and 1, creator, target and object 0 the attacker, object 1 its target.
/// [SignalAttackPending 0x006A4000: 0x006A405A, 0x006A4063, 0x006A4078, 0x006A4085, 0x006A4091, 0x006A40A1, 0x006A40AD;
/// ShotPending 0x007A6591..0x007A65EB]
#[test]
fn command_pending_runs_at_once_on_the_attackers_script_with_its_fields() {
    // The event's target, which DeliverEventScript (0x006985F0) makes the object it runs on for an event left with
    // OBJECT_INVALID (0x0069BB06): GetEventTarget(GetCurrentEvent()) kept as the local object "target".
    #[rustfmt::skip]
    let record_target = vec![
        Op::Action { command: crate::scripting::commands::names::GET_CURRENT_EVENT, args: 0 },
        Op::Action { command: crate::scripting::commands::names::GET_EVENT_TARGET, args: 1 },
        Op::Const(Value::String("target".into())),
        Op::SelfObject,
        Op::Action { command: crate::scripting::commands::names::SET_LOCAL_OBJECT, args: 3 },
    ];
    for ranged in [false, true] {
        let mut tail = record_target.clone();
        tail.extend(result_is(1));
        let (mut w, mut scripts, a, t) = turn_scene(TWO_AHEAD, tail);
        let _ = if ranged {
            shot(&mut w, &mut scripts, a, t)
        } else {
            pending(&mut w, &mut scripts, a, t)
        };
        assert_eq!(
            recorded(&w, a),
            (
                Some(command_pending::KIND),
                Some(1),
                Some(1),
                [Some(a), Some(a), Some(t)]
            ),
            "ranged {ranged}"
        );
        let l = &w.script_state(a).unwrap().locals;
        assert_eq!(l.objects.get("target"), Some(&a), "ranged {ranged}: the event's target");
        assert!(!pending_ran(&w, t), "ranged {ranged}: the target's script is not run");
        let queued: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
        assert!(!queued.contains(&command_pending::KIND), "ranged {ranged}: {queued:?}");
    }
    // The stage's swing: the same fields, read by the attacker's recorder.
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    until_swing(&mut s, a);
    assert_eq!(
        recorded(&s.w, a),
        (
            Some(command_pending::KIND),
            Some(1),
            Some(1),
            [Some(a), Some(a), Some(t)]
        )
    );
}

/// When a shot's COMMAND_PENDING returns, the attack command shall immediately go on only if the command result is 1,
/// whatever the hands' results, and fail with -1 otherwise. [ShotPending 0x007A65F0, 0x007A65FC, 0x007A6645]
#[test]
fn a_shot_goes_on_only_with_the_command_result_1() {
    // (case, the command result the script sets, goes on)
    const CASES: [(&str, i32, bool); 3] = [("1", 1, true), ("0", 0, false), ("2", 2, false)];
    for (case, result, goes_on) in CASES {
        let (mut w, mut scripts, a, t) = turn_scene(TWO_AHEAD, result_is(result));
        let got = shot(&mut w, &mut scripts, a, t);
        assert!(pending_ran(&w, a), "{case}");
        match got {
            Ok(swing) => {
                assert!(goes_on, "{case}");
                assert_eq!(swing.hands.map(|h| h.result), [0, 0], "{case}: no hand set");
            }
            Err(code) => {
                assert!(!goes_on, "{case}");
                assert_eq!(code, FAILED, "{case}");
            }
        }
    }
    // Through the stage: a shooter whose script leaves 0 fails with -1; one that sets 1 goes on.
    let (mut s, a) = shooter(0, Some(0));
    until_ended(&mut s, a);
    assert_eq!(s.ran(a, command_pending::KIND), 1);
    assert_eq!(result_heard(&mut s, a), FAILED);
    let (mut s, a) = shooter(0, Some(1));
    for _ in 0..FRAMES_TO_THE_SHOT {
        if s.ran(a, command_pending::KIND) > 0 {
            break;
        }
        s.frame(FRAME_MS);
    }
    assert_eq!(s.ran(a, command_pending::KIND), 1);
    assert_eq!(s.current(a), ATTACK, "the shot goes on");
    assert_eq!(s.fighters[&a].played.last(), Some(&crate::game::swing::AIM));
}

/// A shooter in [`KIT`]'s tables holding a bow, 5 m from its target, given an attack of `forced`; its script answers
/// COMMAND_PENDING with the command result `answer`, or has no handler.
fn shooter(forced: i32, answer: Option<i32>) -> (Stage, u32) {
    /// A bow of [`KIT`] and its creature's appearance row.
    const BOW: i32 = 10;
    const HUMAN: i32 = 1;
    /// How far the target stands.
    const AWAY: f32 = 5.0;
    let mut s = Stage::new();
    s.data = Some(&KIT);
    let a = armed(&mut s.w, s.area, HUMAN, Some(BOW));
    s.bodies.insert(a, Default::default());
    let mut body = body(Vec3::ZERO);
    body.clips.insert(crate::game::swing::AIM, CLIP);
    body.clips.insert(crate::game::swing::FIRE, CLIP);
    s.bodies.get_mut(&a).unwrap().clips.clone_from(&body.clips);
    s.fighters.insert(a, body);
    let t = s.creature(Vec3::X * AWAY);
    match answer {
        Some(result) => s.listen(a, on(command_pending::KIND, command_result(result))),
        None => s.listen(a, Vec::new()),
    }
    attack(&mut s, a, t, forced);
    (s, a)
}

/// When an attack has a forced result, the attack command shall never run COMMAND_PENDING: a swing plays the result,
/// its records untouched; a shot writes it to the main hand's record and goes on. [Swing 0x007A893E, 0x007A8984;
/// ShotPending 0x007A6554, 0x007A6641, 0x007A6643]
#[test]
fn a_forced_result_runs_no_command_pending() {
    // (case, ranged, the main hand's record after)
    const CASES: [(&str, bool, i32); 2] = [("a swing", false, 0), ("a shot", true, RESULT_MISS)];
    for (case, ranged, main) in CASES {
        let (mut w, mut scripts, a, t) = scripted(1, 0);
        w.orders_mut(a).unwrap().current.as_mut().unwrap().ints = vec![RESULT_MISS];
        w.orders_mut(a).unwrap().command_result = 0;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        let swing = attack_pending(&mut f.game, a, t, ranged).unwrap();
        assert_eq!(
            w.creature_data(a).combat.attack_duration_ms(),
            0,
            "{case}: the scripts did not run"
        );
        assert_eq!(
            swing_key(&swing, forced_result(&w, a), WeaponStyle::None),
            (RESULT_MISS, 3),
            "{case}: the forced result over every hand"
        );
        assert_eq!(w.creature_data(a).attack.hands[0].result, main, "{case}");
    }
    // Through the stage: the swing plays, no event, the records untouched; the shot's main hand holds the result.
    let (mut s, a, t) = fight(CLOSE);
    s.listen(a, Vec::new());
    attack(&mut s, a, t, HIT);
    until_swing(&mut s, a);
    assert_eq!(s.ran(a, command_pending::KIND), 0);
    assert_eq!(hands(&s, a).map(|h| h.result), [0, 0]);
    let (mut s, a) = shooter(HIT, None);
    for _ in 0..FRAMES_TO_THE_SHOT {
        if hands(&s, a)[0].result == HIT {
            break;
        }
        s.frame(FRAME_MS);
    }
    assert_eq!(s.ran(a, command_pending::KIND), 0);
    assert_eq!(s.current(a), ATTACK);
    assert_eq!(hands(&s, a)[0].result, HIT, "the forced result is the main hand's");
}

/// When an attack's turn signals its pending, the attack command shall immediately run COMMAND_PENDING on the owner's
/// script: ints the attack's type and 1, creator and object 0 the owner, object 1 its target. [AttackPendingTurn
/// 0x007A3460: 0x007A353D..0x007A3590]
#[test]
fn an_attacks_turn_runs_command_pending_with_its_fields() {
    let (mut w, mut scripts, owner, target) = turn_scene(TWO_AHEAD, result_is(1));
    assert!(turn(&mut w, &mut scripts, owner, target).is_ok());
    assert_eq!(
        recorded(&w, owner),
        (
            Some(command_pending::KIND),
            Some(ATTACK_TYPE),
            Some(1),
            [Some(owner), Some(owner), Some(target)]
        )
    );
}

/// When an attack's turn's COMMAND_PENDING returns, the attack command shall immediately fail with -1 unless the
/// command result is 1, a 1 left from before passing, and never reset it. [AttackPendingTurn 0x007A3595]
#[test]
fn an_attacks_turn_goes_on_only_with_the_command_result_1() {
    // (case, what the script sets, the result left before, goes on)
    const CASES: [(&str, Option<i32>, i32, bool); 5] = [
        ("the script sets 1", Some(1), 0, true),
        ("the script sets 0 over a 1", Some(0), 1, false),
        ("the script sets 2", Some(2), 0, false),
        ("none set, 0 left", None, 0, false),
        ("none set, 1 left", None, 1, true),
    ];
    for (case, set, before, goes_on) in CASES {
        let (mut w, mut scripts, owner, target) = turn_scene(TWO_AHEAD, set.map_or_else(Vec::new, result_is));
        w.orders_mut(owner).unwrap().command_result = before;
        let got = turn(&mut w, &mut scripts, owner, target);
        assert!(pending_ran(&w, owner), "{case}");
        assert_eq!(got.is_ok(), goes_on, "{case}");
        if goes_on {
            assert_eq!(w.orders(owner).unwrap().command_result, 1, "{case}: not reset");
        } else {
            assert_eq!(got.unwrap_err(), FAILED, "{case}");
        }
    }
}

/// If COMMAND_PENDING's script clears its own command, then the attack command shall end it once, with the clear's -2,
/// and never swing. [ReleaseSubActions 0x00745B10; RunCurrentCommand 0x0073CB60]
#[test]
fn command_pending_that_clears_its_own_command_ends_it_once_as_cleared() {
    let (mut s, a, t) = fight(CLOSE);
    #[rustfmt::skip]
    let clear = vec![
        Op::Const(I(1)),
        Op::SelfObject,
        Op::Action { command: CLEAR_ALL_COMMANDS, args: 2 },
        Op::MovSp(-4),
    ];
    s.listen(a, on(command_pending::KIND, clear));
    attack(&mut s, a, t, 0);
    until_ended(&mut s, a);
    s.frames(3);
    assert_eq!(s.ran(a, command_pending::KIND), 1);
    assert_eq!(result_heard(&mut s, a), CLEARED);
    assert!(s.fighters[&a].played.is_empty(), "no swing after the clear");
}

/// Swing 0x007A87C0 normalizes before Elevation 0x004EE5A0. At half a millimetre 0x00451A30 gives +X.
#[test]
fn geometry_proof_swing_uses_the_normalized_direction_for_elevation() {
    let (mut w, _, a, t) = scripted(1, 0);
    w.orders_mut(a).unwrap().current.as_mut().unwrap().ints = vec![RESULT_MISS];
    w.place_mut(t).unwrap().position = Vec3::X * 0.0005;
    let mut f = crate::scripting::delivery::functions(&mut w);
    assert!(attack_pending(&mut f.game, a, t, false).is_ok());
    f.game.world.place_mut(t).unwrap().position = Vec3::Z * 0.0005;
    let result = attack_pending(&mut f.game, a, t, false);
    assert_eq!(result.err(), None);
}
