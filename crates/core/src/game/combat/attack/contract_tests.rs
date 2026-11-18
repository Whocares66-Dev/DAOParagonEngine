//! The attack's contract (the combat page's part 5, properties 1 to 5 and 12; the ground page's 1 and 4; the commands
//! page's 8), a property a test, at the boundary a script observes: an Attack command made and queued by the script
//! commands, the world's update of the attacker, and the events its script is given. Each property is exact (a result
//! number, an order, an event's content) unless its test says it is to a tolerance.
//!
//! The attacker's body is the recorded one of the carriers' own tests ([`Recorded`]): it stands on open ground, has a
//! swing clip of [`CLIP`] seconds with its impact event at [`IMPACT`], and takes a turn whole. The stage runs the
//! attack's carrier as the app's performer runs it ([`Stage::frame`]).

use crate::game::carrier::recorded::Recorded;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::swing::FLAG_SWING_DISABLED;
use crate::game::combat::attack::tests_support::{KIT, armed, command_result, impact};
use crate::game::combat::attack::{ATTACK_IMPACT, COMMAND_PENDING, FAILED, RESULT_DEATHBLOW, RESULT_MISS};
use crate::game::commands::contract_tests::{FRAME_MS, Stage, on, open_body};
use crate::game::commands::{ATTACK, CLEARED, COMMAND_COMPLETE, DEATHBLOW, SUCCESSFUL};
use crate::game::swing::{ATTACK_SWING, NO_SPACE};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    CLEAR_ALL_COMMANDS, COMMAND_ATTACK, COMMAND_DEATH_BLOW, SET_ATTACK_DURATION, SET_ATTACK_RESULT,
};
use crate::scripting::events::EventData;
use crate::scripting::machine::Op;
use crate::scripting::value::Value;
use crate::test_support::{ANY, Tables, set_health};
use Value::{Float as F, Int as I, Object as O};

/// Where the attacker stands: the middle of the open ground.
const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);
/// A distance between two humans' centres from which a melee attacker strikes without a step: inside the ring's stand
/// distance (the target's space 0.35 + 1.2, plus the attacker's 0.35: `MeleeRing::Claim` 0x007CC2B0) and within both
/// spaces and 1.2 m (`InMeleeReach` 0x006A3D00).
const CLOSE: f32 = 1.8;
/// A distance out of a melee attacker's reach.
const FAR: f32 = 6.0;
/// The swing clip's length, the time of its impact event and of its "Left" impact event, seconds.
const CLIP: f32 = 2.0;
const IMPACT: f32 = 1.0;
const LEFT_IMPACT: f32 = 0.5;
/// The clip less its blend, a fifth of it (`Animation::BlendLength` with the code -2.0, in `CCCreature::
/// PlayAttackAnimationRow` 0x006A41A0).
const SWING: f32 = CLIP - CLIP / 5.0;
/// The scripts' attack duration in a test that sets one.
const DURATION: f32 = 1.25;
/// A hit, as the scripts' COMBAT_RESULT_HIT.
const HIT: i32 = 1;
/// The id of the clip's attack-impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0, its case for id 1), and of
/// its impact-reaction event (its case for id 2).
const EVENT_ATTACK_IMPACT: u32 = 1;
const EVENT_ATTACK_IMPACT_REACTION: u32 = 2;
/// The time of the reaction event in a test's clip that has one, seconds.
const REACTION: f32 = 0.5;
/// The most frames a test waits for a stage of the attack.
const MOST_FRAMES: usize = 100;
/// The effect type of a death (`CGameEffect::CGameEffect(effect, 7)` in `Commands::DeathblowStart` 0x00745E10).
const EFFECT_DEATH: i32 = 7;

/// A body at `here` facing +x, with the swing clip and its marks.
fn body(here: Vec3) -> Recorded {
    let mut body = open_body(here);
    body.clips.insert(ATTACK_SWING, CLIP);
    body.marks.insert(
        ATTACK_SWING,
        vec![
            (IMPACT, EVENT_ATTACK_IMPACT, ""),
            (LEFT_IMPACT, EVENT_ATTACK_IMPACT, "Left"),
        ],
    );
    body
}

/// A stage with an attacker at [`HERE`] facing its target, `away` metres along +x, every creature's personal space a
/// human's. The attacker is shown, so it hears its swing clip's events.
fn fight(away: f32) -> (Stage, u32, u32) {
    let (mut s, attacker, target) = fight_with_no_ground(away);
    s.give_open_ground();
    (s, attacker, target)
}

/// [`fight`] in an area with no walk grid.
fn fight_with_no_ground(away: f32) -> (Stage, u32, u32) {
    let mut s = Stage::new();
    s.data = Some(&crate::world::game::HUMAN_SPACES);
    let attacker = s.creature(HERE);
    let target = s.creature(HERE + Vec3::X * away);
    s.fighters.insert(attacker, body(HERE));
    s.show(attacker);
    (s, attacker, target)
}

/// `AddCommand(attacker, CommandAttack(target, forced))`.
fn attack(s: &mut Stage, attacker: u32, target: u32, forced: i32) {
    let command = s.cmd(attacker, COMMAND_ATTACK, &[O(target), I(forced)]).remove(0);
    s.give(attacker, &command);
}

/// `SetAttackResult(OBJECT_SELF, main, an impact effect, off, an impact effect)`.
fn set_results(main: i32, off: i32) -> Vec<Op> {
    let mut ops = impact(9.0);
    ops.push(Op::Const(I(off)));
    ops.extend(impact(5.0));
    ops.push(Op::Const(I(main)));
    ops.push(Op::SelfObject);
    ops.push(Op::Action {
        command: SET_ATTACK_RESULT,
        args: 5,
    });
    ops
}

/// `SetAttackDuration(OBJECT_SELF, seconds)`.
fn set_duration(seconds: f32) -> Vec<Op> {
    vec![
        Op::Const(F(seconds)),
        Op::SelfObject,
        Op::Action {
            command: SET_ATTACK_DURATION,
            args: 2,
        },
    ]
}

/// The attacker's script answers COMMAND_PENDING with the two hands' results and the command result 1.
fn answers(s: &mut Stage, attacker: u32, main: i32, off: i32) {
    let mut ops = set_results(main, off);
    ops.extend(command_result(1));
    s.listen(attacker, on(COMMAND_PENDING, ops));
}

/// Frames until the attacker's swing clip has begun: the seconds at which it began.
fn until_swing(s: &mut Stage, attacker: u32) -> f32 {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if !s.fighters[&attacker].played.is_empty() {
            return s.now;
        }
    }
    let body = &s.fighters[&attacker];
    panic!("no swing began: {:?} {:?}", body.asked, body.lines);
}

/// Frames until `seconds` after `since`.
fn until(s: &mut Stage, since: f32, seconds: f32) {
    while s.now < since + seconds {
        s.frame(FRAME_MS);
    }
}

/// Frames until the attacker's Attack is its previous command: the seconds at which it was.
fn until_ended(s: &mut Stage, attacker: u32) -> f32 {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.current(attacker) == 0 && s.previous(attacker) == ATTACK {
            return s.now;
        }
    }
    let body = &s.fighters[&attacker];
    panic!("the attack never ended: {:?} {:?}", body.asked, body.lines);
}

/// The ATTACK_IMPACT events queued, taken off the queue: to whom, and the event.
fn impacts(s: &mut Stage) -> Vec<(u32, EventData)> {
    let mut events = s.queued();
    events.retain(|(_, e)| e.kind == ATTACK_IMPACT);
    events
}

/// The result of the one COMMAND_COMPLETE the attacker's script has had, the queue drained first.
fn result_heard(s: &mut Stage, attacker: u32) -> i32 {
    s.drain();
    assert_eq!(s.ran(attacker, COMMAND_COMPLETE), 1);
    s.seen(attacker, &COMMAND_COMPLETE.to_string())
}

/// The attacker's two hands' records.
fn hands(s: &Stage, attacker: u32) -> [Hand; 2] {
    s.w.get(attacker).unwrap().creature.attack.hands
}

/// The order of an attack (`Commands::AttackStart` 0x00742FD0 adds the approach and the command's own step;
/// `CSSubActionHandler::AttackPrepare` 0x007A6150 adds the turn to the target and then the swing): an attacker out of
/// reach walks, in reach it turns to its target, and the swing's clip begins only after the turn.
#[test]
fn an_attack_approaches_then_turns_then_swings() {
    let (mut s, a, t) = fight(FAR);
    s.fighters.get_mut(&a).unwrap().orientation = Some(Vec3::Y);
    attack(&mut s, a, t, HIT);
    s.frames(3);
    let asked = &s.fighters[&a].asked;
    assert!(
        asked.contains(&"walk") && !asked.contains(&"turn_toward") && !asked.contains(&"play_at"),
        "{asked:?}"
    );
    // The walk brought it beside its target.
    let beside = HERE + Vec3::X * (FAR - CLOSE);
    s.w.get_mut(a).unwrap().position = beside;
    s.fighters.get_mut(&a).unwrap().here = beside;
    until_swing(&mut s, a);
    let asked = &s.fighters[&a].asked;
    let first = |what: &str| {
        asked
            .iter()
            .position(|a| *a == what)
            .unwrap_or_else(|| panic!("{what}: {asked:?}"))
    };
    assert!(first("turn_toward") < first("play_at"), "{asked:?}");
    assert_eq!(s.fighters[&a].played, [ATTACK_SWING]);
    assert_eq!(s.current(a), ATTACK);
}

/// Property 1 (`CSSubActionHandler::Swing` 0x007A87C0 calls `CCCreature::SignalAttackPending` 0x006A4000 when the
/// command's forced result is 0; the event is run by `RunEventScript` inside the call): the attacker's script runs
/// COMMAND_PENDING (35), ints 1 and 1, creator and object 0 the attacker, object 1 the target, once, before the swing's
/// clip begins and in the same step.
#[test]
fn p1_a_swing_with_no_forced_result_runs_command_pending_before_its_clip_begins() {
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    for _ in 0..MOST_FRAMES {
        let before = s.ran(a, COMMAND_PENDING);
        s.frame(FRAME_MS);
        if !s.fighters[&a].played.is_empty() {
            assert_eq!(before, 0, "the event and the clip's start are of one step");
            break;
        }
    }
    assert_eq!(s.fighters[&a].played, [ATTACK_SWING]);
    assert_eq!(s.ran(a, COMMAND_PENDING), 1);
    assert_eq!(
        (s.seen(a, "kind"), s.seen(a, "i0"), s.seen(a, "i1")),
        (COMMAND_PENDING, 1, 1)
    );
    let o = s.w.get(a).unwrap();
    let object = |name: &str| o.locals.objects.get(name).copied();
    assert_eq!(
        (object("creator"), object("o0"), object("o1")),
        (Some(a), Some(a), Some(t))
    );
}

/// Property 1 (`CSSubActionHandler::Swing` 0x007A87C0: a forced result is taken as the result, the mask as both hands,
/// with no call of `SignalAttackPending` and no write of a record): with a forced result no COMMAND_PENDING runs, the
/// swing plays, and both hands' records stay as they were.
#[test]
fn p1_a_forced_result_runs_no_command_pending_and_leaves_the_records_untouched() {
    let (mut s, a, t) = fight(CLOSE);
    s.listen(a, Vec::new());
    attack(&mut s, a, t, HIT);
    until_swing(&mut s, a);
    assert_eq!(s.ran(a, COMMAND_PENDING), 0);
    assert_eq!(hands(&s, a).map(|h| h.result), [0, 0]);
}

/// Property 1 (`CCCreature::GetSwingResults` 0x006A40D0 answers false when neither hand has a result or either has 4,
/// and `CSSubActionHandler::Swing` 0x007A87C0 then answers -1): a swing whose COMMAND_PENDING left no result on either
/// hand, or a deathblow result on one, fails the command with -1 and plays nothing.
#[test]
fn p1_a_swing_fails_with_minus_one_without_a_result_or_with_a_deathblow_result() {
    for results in [None, Some((RESULT_DEATHBLOW, 0)), Some((HIT, RESULT_DEATHBLOW))] {
        let (mut s, a, t) = fight(CLOSE);
        match results {
            Some((main, off)) => answers(&mut s, a, main, off),
            None => s.listen(a, on(COMMAND_PENDING, command_result(1))),
        }
        attack(&mut s, a, t, 0);
        until_ended(&mut s, a);
        assert_eq!(result_heard(&mut s, a), FAILED, "{results:?}");
        assert!(s.fighters[&a].played.is_empty(), "{results:?}");
    }
}

/// Property 1 (`CSSubActionHandler::ShotPending` 0x007A6490: COMMAND_PENDING run at once for a forced result of 0, then
/// -1 unless the owner's result word is 1; a forced result is written to the main hand's record and no event runs): a
/// shot fails with -1 when the script leaves the command result other than 1, goes on when it is 1, and with a forced
/// result runs no event and has that result in the main hand's record.
#[test]
fn p1_a_shot_goes_on_only_if_command_pending_leaves_the_command_result_at_one() {
    /// Frames enough for a shooter in range to draw standing and turn before its shot.
    const FRAMES_TO_THE_SHOT: usize = 40;
    /// A bow of [`KIT`] and its creature's appearance row.
    const BOW: i32 = 10;
    const HUMAN: i32 = 1;
    let shooter = |forced: i32, answer: Option<i32>| {
        let mut s = Stage::new();
        s.data = Some(&KIT);
        let a = armed(&mut s.w, s.area, HUMAN, Some(BOW));
        s.bodies.insert(a, Default::default());
        let mut shooter = body(Vec3::ZERO);
        shooter.clips.insert(crate::game::swing::AIM, CLIP);
        shooter.clips.insert(crate::game::swing::FIRE, CLIP);
        s.fighters.insert(a, shooter);
        let t = s.creature(Vec3::X * 5.0);
        match answer {
            Some(result) => s.listen(a, on(COMMAND_PENDING, command_result(result))),
            None => s.listen(a, Vec::new()),
        }
        attack(&mut s, a, t, forced);
        (s, a)
    };
    let (mut s, a) = shooter(0, Some(0));
    until_ended(&mut s, a);
    assert_eq!(s.ran(a, COMMAND_PENDING), 1);
    assert_eq!(result_heard(&mut s, a), FAILED);
    let (mut s, a) = shooter(0, Some(1));
    // The approach, the standing draw (48, its clip's time) and the turn come first.
    for _ in 0..FRAMES_TO_THE_SHOT {
        if s.ran(a, COMMAND_PENDING) > 0 {
            break;
        }
        s.frame(FRAME_MS);
    }
    assert_eq!(s.ran(a, COMMAND_PENDING), 1);
    assert_eq!(s.current(a), ATTACK, "the shot goes on");
    let (mut s, a) = shooter(HIT, None);
    for _ in 0..FRAMES_TO_THE_SHOT {
        if hands(&s, a)[0].result == HIT {
            break;
        }
        s.frame(FRAME_MS);
    }
    assert_eq!(s.ran(a, COMMAND_PENDING), 0);
    assert_eq!(s.current(a), ATTACK);
    assert_eq!(hands(&s, a)[0].result, HIT, "the forced result is the main hand's");
}

/// Property 2 (`CSSubActionHandler::Swing` 0x007A87C0: with the sub-action's flag 0 set a run tests the attacker, its
/// death and its effect flag bit 2, and then only waits; the target is not asked again): a target that dies while the
/// clip plays leaves the swing to end with success at its time, and an attacker whose effects disable its combat
/// while the clip plays fails the command with -8 at its next step.
#[test]
fn p2_a_swing_under_way_tests_only_its_attacker() {
    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    until_swing(&mut s, a);
    set_health(&mut s.w, t, 0.0);
    until_ended(&mut s, a);
    assert_eq!(s.completes(a), [(ATTACK, SUCCESSFUL)]);

    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    until_swing(&mut s, a);
    s.w.get_mut(a).unwrap().effects.push(crate::game::effects::EffectData {
        flags: FLAG_SWING_DISABLED,
        ..Default::default()
    });
    s.frame(FRAME_MS);
    assert_eq!((s.current(a), s.previous(a)), (0, ATTACK), "ended in that step");
    assert_eq!(s.completes(a), [(ATTACK, crate::game::combat::ability::DISABLED)]);
}

/// Property 3, to a tolerance of two steps (`CCCreature::PlayAttackAnimationRow` 0x006A41A0 answers the clip's length
/// less its blend, or with an attack duration above 0 that duration; `CSSubActionHandler::Swing` 0x007A87C0 makes it the
/// sub-action's length): the swing lasts the clip's length less its blend, and with the scripts' SetAttackDuration that
/// duration; the command ends with success at the step after.
#[test]
fn p3_a_swing_lasts_the_clip_less_its_blend_or_the_scripts_duration() {
    let lasted = |s: &mut Stage, a: u32| {
        let began = until_swing(s, a);
        until_ended(s, a) - began
    };
    let steps = 2.0 * FRAME_MS / 1000.0;
    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    let time = lasted(&mut s, a);
    assert!((SWING..=SWING + steps).contains(&time), "{time}");
    assert_eq!(s.completes(a), [(ATTACK, SUCCESSFUL)]);

    let (mut s, a, t) = fight(CLOSE);
    let mut ops = set_results(HIT, 0);
    ops.extend(set_duration(DURATION));
    ops.extend(command_result(1));
    s.listen(a, on(COMMAND_PENDING, ops));
    attack(&mut s, a, t, 0);
    let time = lasted(&mut s, a);
    assert!((DURATION..=DURATION + steps).contains(&time), "{time}");
    assert_eq!(result_heard(&mut s, a), SUCCESSFUL);
}

/// Property 3 (`CSSubActionHandler::Swing` 0x007A87C0 asks `CombatAnimTable::PickNonRepeating` 0x00A3AFE0 for the row of
/// table 104 under the key of the merged result and the hands that struck, and plays that row's AttackerAnimation): a
/// forced hit plays one of the table's hit rows and a forced miss its miss row; and over a run of hits the attacker
/// never plays the row it played last, the key having three.
#[test]
fn p3_a_swing_plays_a_row_of_the_table_for_its_result_and_never_the_same_row_twice_running() {
    use crate::game::swing::{NO_LIST_ANSWER, SWING_TABLE};
    /// The table's WeaponWield of a main hand's row and of an off hand's.
    const MAIN_HAND: i32 = 1;
    const OFF_HAND: i32 = 2;
    /// A result no swing of this test has, and the animation of the off hand's row for it: the row makes the key's
    /// hands field two bits wide, as the game's table is (`ComputeColumnWidths` 0x00A3AE10).
    const BACKSTAB: i32 = 9;
    const OFF_HAND_ROW: i32 = 399;
    /// The animations of the table's three hit rows and of its one miss row.
    const HIT_ROWS: [i32; 3] = [301, 302, 303];
    const MISS_ROW: i32 = 310;
    /// The swings of the run of hits.
    const SWINGS: usize = 12;
    let mut table = crate::test_support::TableRows::default().float(crate::TABLE_APPEARANCE, "PerSpace", ANY, 0.35);
    let mut ids = vec![NO_LIST_ANSWER];
    let rows = HIT_ROWS
        .map(|row| (MAIN_HAND, row, HIT))
        .into_iter()
        .chain([(MAIN_HAND, MISS_ROW, RESULT_MISS), (OFF_HAND, OFF_HAND_ROW, BACKSTAB)]);
    for (hand, animation, result) in rows {
        let id = ids.len() as i32;
        ids.push(id);
        table = table
            .int(SWING_TABLE, "WeaponWield", id, hand)
            .int(SWING_TABLE, "AttackerResult", id, result)
            .int(SWING_TABLE, "AttackerAnimation", id, animation);
    }
    let (mut s, a, t) = fight(CLOSE);
    let table: &'static crate::test_support::TableRows = Box::leak(Box::new(table.ids(SWING_TABLE, &ids)));
    s.data = Some(table);
    let body = s.fighters.get_mut(&a).unwrap();
    for row in HIT_ROWS.into_iter().chain([MISS_ROW]) {
        body.clips.insert(row, CLIP);
    }
    // The clip of one attack command of the forced result, the command run to its end.
    let swung = |s: &mut Stage, forced: i32| {
        s.fighters.get_mut(&a).unwrap().played.clear();
        attack(s, a, t, forced);
        until_swing(s, a);
        let played = s.fighters[&a].played.clone();
        until_ended(s, a);
        assert_eq!(played.len(), 1, "one clip a swing: {played:?}");
        played[0]
    };
    let mut last = None;
    for _ in 0..SWINGS {
        let row = swung(&mut s, HIT);
        assert!(HIT_ROWS.contains(&row), "a hit plays a hit's row, not {row}");
        assert_ne!(Some(row), last, "the same row twice running");
        last = Some(row);
    }
    assert_eq!(swung(&mut s, RESULT_MISS), MISS_ROW);
}

/// Property 4 (`CCCreature::OnAnimEventAttackImpact` 0x006A6230 takes the main hand's record for an event not named
/// with "Left"; `CCCreature::RaiseAttackImpact` 0x006A6080 queues the event with `AIMaster::AddEventDeltaTime`): at the
/// clip's attack-impact event ATTACK_IMPACT (29) is queued, not run, to the attacker: creator and object 0 the
/// attacker, object 1 and the event's target the record's target, int 0 its result, int 1 its effect id; and not before
/// the event's time.
#[test]
fn p4_the_clips_impact_event_queues_attack_impact_from_the_main_hands_record() {
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    let began = until_swing(&mut s, a);
    let record = hands(&s, a)[0];
    assert_eq!((record.result, record.target), (HIT, t));
    until(&mut s, began, IMPACT - 2.0 * FRAME_MS / 1000.0);
    assert!(impacts(&mut s).is_empty(), "nothing before the event");
    until(&mut s, began, IMPACT + FRAME_MS / 1000.0);
    let raised = impacts(&mut s);
    assert_eq!(raised.len(), 1);
    let (to, e) = &raised[0];
    assert_eq!((*to, e.creator, e.target), (a, a, t));
    assert_eq!(e.objects, [a, t]);
    assert_eq!(e.ints, [HIT, record.effect]);
    assert_eq!(s.ran(a, ATTACK_IMPACT), 0, "queued, not run");
}

/// Property 4 (`CCCreature::OnAnimEventAttackImpact` 0x006A6230: an event whose name contains "Left" takes the off
/// hand's record): the clip's "Left" impact raises the off hand's result and its plain impact the main hand's.
#[test]
fn p4_an_impact_event_named_left_raises_the_off_hands_record() {
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, RESULT_MISS, HIT);
    attack(&mut s, a, t, 0);
    let began = until_swing(&mut s, a);
    until(&mut s, began, LEFT_IMPACT + FRAME_MS / 1000.0);
    let left: Vec<i32> = impacts(&mut s).iter().map(|(_, e)| e.ints[0]).collect();
    assert_eq!(left, [HIT], "the off hand's at the Left event");
    until(&mut s, began, IMPACT + FRAME_MS / 1000.0);
    let plain: Vec<i32> = impacts(&mut s).iter().map(|(_, e)| e.ints[0]).collect();
    assert_eq!(plain, [RESULT_MISS], "the main hand's at the plain event");
}

/// Property 4 (`CCCreature::RaiseAttackImpact` 0x006A6080 reads the record when the event is handed out): the event
/// carries the hand's record as it stands at that moment, so a result a script sets after the swing began is the one
/// raised.
#[test]
fn p4_the_impact_carries_the_record_as_it_stands_at_the_event() {
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    let began = until_swing(&mut s, a);
    let (first, second) = (
        crate::test_support::effect_cell(&mut s.w),
        crate::test_support::effect_cell(&mut s.w),
    );
    s.cmd(a, SET_ATTACK_RESULT, &[O(a), I(RESULT_MISS), first, I(0), second]);
    until(&mut s, began, IMPACT + FRAME_MS / 1000.0);
    let raised: Vec<i32> = impacts(&mut s).iter().map(|(_, e)| e.ints[0]).collect();
    assert_eq!(raised, [RESULT_MISS]);
}

/// Property 4 (the blow is raised by the clip's impact event alone, `CCCreature::OnAnimationEvent` 0x006C0BF0's case
/// 1; `CSSubActionHandler::Swing` 0x007A87C0 raises none): a swing whose clip has no impact event runs its time and
/// ends with success, and no ATTACK_IMPACT is raised.
#[test]
fn p4_a_swing_whose_clip_has_no_impact_event_strikes_nothing() {
    let (mut s, a, t) = fight(CLOSE);
    s.fighters.get_mut(&a).unwrap().marks.clear();
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    until_swing(&mut s, a);
    until_ended(&mut s, a);
    s.frames(2);
    assert!(impacts(&mut s).is_empty());
    assert_eq!(result_heard(&mut s, a), SUCCESSFUL);
}

/// Property 4 with animation's property 7 (`ClientAIMaster::Update` 0x0064A2D0 hands events out to the objects on
/// its shown list and drops the rest, 0x0064A4A1): an attacker out of the scene hears none of its clip's events, so
/// its swing strikes nothing.
#[test]
fn p4_an_attacker_that_is_not_shown_strikes_nothing() {
    let mut s = Stage::new();
    s.give_open_ground();
    s.data = Some(&crate::world::game::HUMAN_SPACES);
    let a = s.creature(HERE);
    let t = s.creature(HERE + Vec3::X * CLOSE);
    s.fighters.insert(a, body(HERE));
    s.hide(a);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    until_swing(&mut s, a);
    until_ended(&mut s, a);
    s.frames(2);
    assert!(impacts(&mut s).is_empty());
}

/// Property 4's other event (`CCCreature::OnAttackImpactReactionEvent` 0x006AB040, the switch's case 2): at the
/// clip's reaction event a hand whose record is a miss asks its target's evade, once; a hit asks none.
#[test]
fn p4_the_clips_reaction_event_asks_the_evade_of_a_miss_target() {
    for (result, evades) in [(RESULT_MISS, 1), (HIT, 0)] {
        let (mut s, a, t) = fight(CLOSE);
        s.fighters
            .get_mut(&a)
            .unwrap()
            .marks
            .insert(ATTACK_SWING, vec![(REACTION, EVENT_ATTACK_IMPACT_REACTION, "")]);
        answers(&mut s, a, result, 0);
        attack(&mut s, a, t, 0);
        let began = until_swing(&mut s, a);
        until(&mut s, began, REACTION + 2.0 * FRAME_MS / 1000.0);
        let asked: Vec<(u32, u32)> = s.heard.evades.clone();
        assert_eq!(asked.len(), evades, "{result}");
        assert!(asked.iter().all(|&pair| pair == (a, t)));
        until_ended(&mut s, a);
        assert_eq!(s.heard.evades.len(), evades, "once");
    }
}

/// Property 4 (`CCCreature::RaiseAttackImpact` 0x006A6080 returns at once for a record whose result is 0;
/// `CSSubActionHandler::Swing` 0x007A87C0 writes no record for a forced result): a swing of a forced result, no script
/// having set a record, raises no ATTACK_IMPACT at its clip's events.
#[test]
fn p4_an_impact_event_raises_nothing_for_a_record_with_no_result() {
    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    let began = until_swing(&mut s, a);
    until(&mut s, began, IMPACT + 2.0 * FRAME_MS / 1000.0);
    assert!(impacts(&mut s).is_empty());
    assert_eq!(s.current(a), ATTACK, "the swing is still under way");
}

/// Property 5 (`Commands::EndShared` 0x00746900: both hands' records set to {0, -1, -1} and the attack and aim-loop
/// times to 0 at every command's end): when the clear that ends an attack returns, the records and the times are
/// reset, and the clip's impact event, coming after, raises nothing.
#[test]
fn p5_a_commands_end_resets_both_hands_records_so_a_later_impact_raises_nothing() {
    let (mut s, a, t) = fight(CLOSE);
    let mut ops = set_results(HIT, HIT);
    ops.extend(set_duration(DURATION));
    ops.extend(command_result(1));
    s.listen(a, on(COMMAND_PENDING, ops));
    attack(&mut s, a, t, 0);
    until_swing(&mut s, a);
    assert_eq!(hands(&s, a).map(|h| h.result), [HIT, HIT]);
    assert!(s.w.get(a).unwrap().creature.combat.attack_duration_ms() > 0);
    s.cmd(a, CLEAR_ALL_COMMANDS, &[O(a), I(1)]);
    assert_eq!(hands(&s, a), [Hand::RESET, Hand::RESET]);
    let combat = &s.w.get(a).unwrap().creature.combat;
    assert_eq!((combat.attack_duration_ms(), combat.aim_loop_ms()), (0, 0));
    assert_eq!(result_heard(&mut s, a), CLEARED);
    s.frames((CLIP / (FRAME_MS / 1000.0)) as usize);
    assert!(impacts(&mut s).is_empty());
}

/// Property 5 for the step's own end (`Commands::EndShared` 0x00746900 is every end handler's last call, and resets the
/// records in the call, after the event): when the step in which an attack fails returns, its target gone, both records
/// are reset, the results a script set meanwhile with them.
#[test]
fn p5_a_failures_end_resets_the_records_inside_the_step() {
    let (mut s, a, t) = fight(FAR);
    attack(&mut s, a, t, HIT);
    s.frames(2);
    let (first, second) = (
        crate::test_support::effect_cell(&mut s.w),
        crate::test_support::effect_cell(&mut s.w),
    );
    s.cmd(a, SET_ATTACK_RESULT, &[O(a), I(HIT), first, I(HIT), second]);
    assert_eq!(hands(&s, a).map(|h| h.result), [HIT, HIT]);
    s.w.destroy(t);
    s.frame(FRAME_MS);
    assert_eq!((s.current(a), s.previous(a)), (0, ATTACK));
    assert_eq!(hands(&s, a), [Hand::RESET, Hand::RESET]);
}

/// The commands page's property 8 (`CurrentActionQueue::ReleaseSubActions` 0x00745B10 keeps the sub-action whose
/// handler is running and marks the command cleared under it; `CCObject::RunCurrentCommand` 0x0073CB60 then answers -2,
/// and the step's own end finds no current command): a COMMAND_PENDING script that clears its own command ends it once,
/// with the clear's -2, and no swing follows.
#[test]
fn c8_command_pending_that_clears_its_own_command_ends_it_once_as_cleared() {
    let (mut s, a, t) = fight(CLOSE);
    let clear = vec![
        Op::Const(I(1)),
        Op::SelfObject,
        Op::Action {
            command: CLEAR_ALL_COMMANDS,
            args: 2,
        },
        Op::MovSp(-4),
    ];
    s.listen(a, on(COMMAND_PENDING, clear));
    attack(&mut s, a, t, 0);
    until_ended(&mut s, a);
    s.frames(3);
    assert_eq!(s.ran(a, COMMAND_PENDING), 1);
    assert_eq!(result_heard(&mut s, a), CLEARED);
    assert!(s.fighters[&a].played.is_empty(), "no swing after the clear");
}

/// The ground page's property 1 (`CSSubActionHandler::ApproachMelee` 0x007AA560 asks the target for the attacker's
/// place on its ring at each update, and answers -5 when no ring gives one; `MeleeRing::StandPoint` 0x007CBA90 refuses a
/// point where the walk grid's circle test fails, which it does everywhere in an area with no grid): an approach that
/// finds no place on any ring ends the command with -5.
#[test]
fn g1_an_approach_with_no_place_on_the_targets_rings_ends_with_minus_five() {
    let (mut s, a, t) = fight_with_no_ground(FAR);
    attack(&mut s, a, t, HIT);
    until_ended(&mut s, a);
    assert_eq!(s.completes(a), [(ATTACK, NO_SPACE)]);
}

/// The ground page's property 4 (`Commands::EndShared` 0x00746900 calls `CCCreature::ReleaseMeleeRingClaim` 0x006A3610
/// with the ended command's object 0): the claim an approach made on its target's ring is gone when the clear that ends
/// the command returns.
#[test]
fn g4_a_commands_end_releases_its_claim_on_the_targets_ring() {
    /// More rings than a creature has (`CCCreature::CreateMeleeRings` 0x006AC2A0: ring 0 and tables 125 to 133).
    const RINGS: usize = 10;
    let held = |s: &Stage, t: u32, a: u32| {
        (0..RINGS).any(|ring| crate::game::combat::melee_ring::claimants(&s.w, t, ring).contains(&a))
    };
    let (mut s, a, t) = fight(FAR);
    attack(&mut s, a, t, HIT);
    s.frames(2);
    assert!(held(&s, t, a), "the approach claims a place");
    s.cmd(a, CLEAR_ALL_COMMANDS, &[O(a), I(1)]);
    assert!(!held(&s, t, a), "released in the end");
}

/// Property 12 (`Commands::DeathblowStart` 0x00745E10: for a humanoid attacker and a creature target a death effect,
/// type 7, is made with the attacker its creator and added to the target inside the start): after the step that starts
/// a deathblow command its target holds a death effect whose creator is the attacker.
#[test]
fn p12_a_deathblows_start_gives_its_target_a_death_effect_made_by_the_attacker() {
    /// A script's death type that names its row itself (`Commands::DeathblowStart` 0x00745E10, a row other than 0).
    const SCRIPT_ROW: i32 = 3;
    /// Every appearance a combat humanoid's, and every animation row named: the cast the start adds is a play of a
    /// row the animation table knows (`CSSubActionHandler::PlayAnimation` 0x007A4390 fails a row without a name).
    const HUMANOIDS: Tables = Tables {
        strings: &[
            (crate::TABLE_APPEARANCE, "CombatModelTree", ANY, "combat_humanoid"),
            (
                crate::game::commands::animation::TABLE_ANIMATIONS,
                "AnimName",
                ANY,
                "clip",
            ),
        ],
        ..Tables::NONE
    };
    let (mut s, a, t) = fight(CLOSE);
    s.data = Some(&HUMANOIDS);
    for c in [a, t] {
        s.w.get_mut(c).unwrap().appearance = 1;
    }
    let blow = s.cmd(a, COMMAND_DEATH_BLOW, &[O(t), I(SCRIPT_ROW)]).remove(0);
    s.give(a, &blow);
    s.frame(FRAME_MS);
    assert_eq!(s.current(a), DEATHBLOW);
    let killed =
        s.w.get(t)
            .unwrap()
            .effects
            .iter()
            .any(|e| e.kind == EFFECT_DEATH && e.creator == a);
    assert!(killed, "the death effect is the start's");
}
